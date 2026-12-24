import assert from 'node:assert/strict';
import { Buffer } from 'node:buffer';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import test from 'node:test';
import { setImmediate } from 'node:timers/promises';
import { appendChapterVersion } from './incremental-store.mjs';
import { openSelectiveHistory, writeSelectiveHistory } from './selective-store.mjs';
import { createWorkload } from './workload.mjs';

function fixture(t) {
	const directory = mkdtempSync(join(tmpdir(), 'incremental-history-'));
	t.after(() => rmSync(directory, { recursive: true, force: true }));
	const path = join(directory, 'history.sqlite');
	const workload = createWorkload({
		books: 2,
		chaptersPerBook: 3,
		paragraphsPerChapter: 4,
		editsPerBranch: 5,
	});
	writeSelectiveHistory(path, workload);
	const itemId = 'book-1-chapter-1';
	const active = workload.points.find((point) => point.id === workload.active);
	const chapter = active.items.find((item) => item.id === itemId);
	const doc = structuredClone(chapter.content);
	doc.content.push({
		type: 'paragraph',
		content: [{ type: 'text', text: 'Une lumière à Québec.' }],
	});
	const request = Object.freeze({
		expectedPoint: active.id,
		nextPoint: 'incremental-save',
		itemId,
		chapterJson: JSON.stringify(doc, null, 2),
	});
	return { path, request, doc, alternate: workload.alternate };
}

function readRows(database, sql) {
	const rows = database.prepare(sql).all();
	return rows.map((row) => ({ ...row }));
}

function readSnapshot(database) {
	return {
		points: readRows(database, 'SELECT * FROM points ORDER BY point_key'),
		versions: readRows(database, 'SELECT * FROM item_versions ORDER BY version'),
		bodies: readRows(
			database,
			'SELECT version, hex(payload) AS payload FROM item_bodies ORDER BY version',
		),
		links: readRows(database, 'SELECT * FROM point_items ORDER BY point_key, ordinal'),
		heads: readRows(database, 'SELECT * FROM history_heads ORDER BY singleton'),
	};
}

function reopenSnapshot(path) {
	const database = new DatabaseSync(path, { readOnly: true });
	try {
		return readSnapshot(database);
	} finally {
		database.close();
	}
}

function assertAppend(before, after, request) {
	const activeKey = before.heads[0].active_key;
	const activeLinks = before.links.filter((row) => row.point_key === activeKey);
	const selectedLink = activeLinks.find((row) => row.item_id === request.itemId);
	const selectedVersion = before.versions.find((row) => row.version === selectedLink.version);
	const { point_key: pointKey } = after.points.at(-1);
	const { version } = after.versions.at(-1);
	const { version: bodyVersion } = after.bodies.at(-1);
	assert.ok(pointKey > before.points.at(-1).point_key);
	assert.ok(version > before.versions.at(-1).version);
	assert.ok(bodyVersion > before.bodies.at(-1).version);

	const newLinks = activeLinks.map((row) =>
		row.item_id === request.itemId
			? { ...row, point_key: pointKey, version, body_version: bodyVersion }
			: { ...row, point_key: pointKey },
	);
	const bytes = Buffer.from(request.chapterJson, 'utf8');
	const payload = bytes.toString('hex').toUpperCase();
	assert.deepEqual(after, {
		points: [
			...before.points,
			{ point_key: pointKey, id: request.nextPoint, parent_key: activeKey },
		],
		versions: [...before.versions, { ...selectedVersion, version }],
		bodies: [...before.bodies, { version: bodyVersion, payload }],
		links: [...before.links, ...newLinks],
		heads: [{ singleton: 1, active_key: pointKey }],
	});
	return {
		pointId: request.nextPoint,
		version,
		bodyVersion,
		bodyBytes: bytes.byteLength,
		metadata: { points: 1, versions: 1, references: newLinks.length, heads: 1 },
	};
}

test('appends one chapter body and a complete point without changing older rows', async (t) => {
	const { path, request, doc } = fixture(t);
	const database = new DatabaseSync(path);
	try {
		// Advance body IDs without adding a metadata version.
		database.exec(`
			INSERT INTO item_bodies (version, payload)
			SELECT max(version) + 10, X'' FROM item_versions
		`);
	} finally {
		database.close();
	}
	const before = reopenSnapshot(path);
	const receipt = await appendChapterVersion(path, request);
	const after = reopenSnapshot(path);
	assert.deepEqual(receipt, assertAppend(before, after, request));

	const history = openSelectiveHistory(path);
	try {
		const active = history.readActiveCatalog();
		assert.equal(active.id, request.nextPoint);
		assert.equal(active.parent, request.expectedPoint);
		const item = active.items.find(({ id }) => id === request.itemId);
		assert.notEqual(receipt.bodyVersion, receipt.version);
		assert.equal(item.version, receipt.version);
		assert.equal(item.bodyVersion, receipt.bodyVersion);
		assert.deepEqual(history.readStats(), { bodyReads: 0, bodyBytes: 0 });
		assert.deepEqual(history.readBody(active.id, request.itemId), {
			version: receipt.bodyVersion,
			bytes: receipt.bodyBytes,
			body: doc,
		});
	} finally {
		history.close();
	}
});

test('rejects stale, unknown, non-chapter, reused, and invalid requests without changes', async (t) => {
	const { path, request, alternate } = fixture(t);
	const before = reopenSnapshot(path);
	const oversized = JSON.stringify({ type: 'doc', content: [{ text: 'é'.repeat(33_000) }] });
	assert.ok(oversized.length < 64 * 1024);
	assert.ok(Buffer.byteLength(oversized) > 64 * 1024);
	const cases = [
		[{ expectedPoint: alternate }, /Stale base/],
		[{ itemId: 'missing' }, /Unknown item/],
		[{ itemId: 'note-map' }, /not a chapter/],
		[{ itemId: 'book-1' }, /not a chapter/],
		[{ nextPoint: alternate }, /History point already exists/],
		[{ nextPoint: 123 }, /IDs must be strings/],
		[{ chapterJson: {} }, /chapterJson must be a string/],
		[{ chapterJson: '{' }, SyntaxError],
		[{ chapterJson: 'null' }, /chapter doc/],
		[{ chapterJson: '{"type":"paragraph","content":[]}' }, /chapter doc/],
		[{ chapterJson: '{"type":"doc","content":{}}' }, /chapter doc/],
		[{ chapterJson: oversized }, /exceeds .* UTF-8 bytes/],
	];
	function unexpectedHook() {
		assert.fail('Invalid requests must not reach the pre-commit hook');
	}
	for (const [overrides, error] of cases) {
		await assert.rejects(
			appendChapterVersion(path, { ...request, ...overrides }, unexpectedHook),
			error,
		);
		assert.deepEqual(reopenSnapshot(path), before);
	}
});

test('a fresh reader sees the old point during a staged append that rolls back and can be retried', async (t) => {
	const { path, request } = fixture(t);
	const before = reopenSnapshot(path);
	const exec = DatabaseSync.prototype.exec;
	let writer;
	function captureWriter(sql) {
		const result = exec.call(this, sql);
		if (sql === 'BEGIN IMMEDIATE') {
			writer = this;
		}
		return result;
	}
	t.mock.method(DatabaseSync.prototype, 'exec', captureWriter);
	const failure = new Error('Abort the staged save');
	async function pauseAndAbort() {
		await setImmediate();
		assertAppend(before, readSnapshot(writer), request);
		assert.deepEqual(reopenSnapshot(path), before);
		const history = openSelectiveHistory(path);
		try {
			assert.equal(history.readActiveCatalog().id, request.expectedPoint);
			assert.throws(() => history.readCatalog(request.nextPoint), /Unknown history point/);
		} finally {
			history.close();
		}
		throw failure;
	}
	await assert.rejects(
		appendChapterVersion(path, request, pauseAndAbort),
		(error) => error === failure,
	);
	assert.deepEqual(reopenSnapshot(path), before);

	const receipt = await appendChapterVersion(path, request);
	const after = reopenSnapshot(path);
	assert.deepEqual(receipt, assertAppend(before, after, request));
});
