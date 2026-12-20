import assert from 'node:assert/strict';
import { Buffer } from 'node:buffer';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import test from 'node:test';
import { setImmediate } from 'node:timers/promises';
import { appendGroupedAction, undoGroupedAction } from './grouped-store.mjs';
import { openSelectiveHistory, writeSelectiveHistory } from './selective-store.mjs';
import { createWorkload } from './workload.mjs';

function fixture(t) {
	const directory = mkdtempSync(join(tmpdir(), 'grouped-history-'));
	t.after(() => rmSync(directory, { recursive: true, force: true }));
	const path = join(directory, 'history.sqlite');
	const workload = createWorkload({
		books: 2,
		chaptersPerBook: 3,
		paragraphsPerChapter: 4,
		editsPerBranch: 5,
	});
	writeSelectiveHistory(path, workload);
	const chapterId = 'book-1-chapter-2';
	const active = workload.points.find(({ id }) => id === workload.active);
	const chapter = active.items.find(({ id }) => id === chapterId);
	const doc = structuredClone(chapter.content);
	doc.content.push({
		type: 'paragraph',
		content: [{ type: 'text', text: 'Une lumière à Québec.' }],
	});
	const request = Object.freeze({
		expectedPoint: active.id,
		nextPoint: 'grouped-save',
		chapterId,
		chapterJson: JSON.stringify(doc, null, 2),
		noteId: 'note-map',
		noteText: 'Le quai s’illumine après la marée.',
		moveId: 'book-2-chapter-1',
		destinationBookId: 'book-1',
	});
	return { path, request, alternate: workload.alternate };
}

function rows(database, sql) {
	const result = database.prepare(sql).all();
	return result.map((row) => ({ ...row }));
}

function snapshot(database) {
	return {
		points: rows(database, 'SELECT * FROM points ORDER BY point_key'),
		versions: rows(database, 'SELECT * FROM item_versions ORDER BY version'),
		bodies: rows(
			database,
			'SELECT version, hex(payload) AS payload FROM item_bodies ORDER BY version',
		),
		links: rows(database, 'SELECT * FROM point_items ORDER BY point_key, ordinal'),
		heads: rows(database, 'SELECT * FROM history_heads ORDER BY singleton'),
	};
}

function reopenSnapshot(path) {
	const database = new DatabaseSync(path, { readOnly: true });
	try {
		return snapshot(database);
	} finally {
		database.close();
	}
}

function assertAppend(before, after, request) {
	const activeKey = before.heads[0].active_key;
	const activeLinks = before.links.filter((row) => row.point_key === activeKey);
	const activeVersions = new Map(before.versions.map((row) => [row.version, row]));
	const moved = activeLinks.find((row) => row.item_id === request.moveId);
	const oldPlacement = activeVersions.get(moved.version);
	const siblings = activeLinks
		.map((row) => activeVersions.get(row.version))
		.filter((row) => row.parent_id === request.destinationBookId);
	const positions = siblings.map((row) => row.position);
	const position = Math.max(...positions) + 1;
	const { point_key: pointKey } = after.points.at(-1);
	const { version: placementVersion } = after.versions.at(-1);
	assert.ok(pointKey > before.points.at(-1).point_key);
	assert.ok(placementVersion > before.versions.at(-1).version);
	const newPoint = { point_key: pointKey, id: request.nextPoint, parent_key: activeKey };
	const newPlacement = {
		...oldPlacement,
		version: placementVersion,
		parent_id: request.destinationBookId,
		position,
	};

	const newLinks = after.links.filter((row) => row.point_key === pointKey);
	const { body_version: chapterBody } = newLinks.find((row) => row.item_id === request.chapterId);
	const { body_version: noteBody } = newLinks.find((row) => row.item_id === request.noteId);
	const previousBody = before.bodies.at(-1).version;
	assert.ok(chapterBody > previousBody);
	assert.ok(noteBody > previousBody);
	assert.notEqual(chapterBody, noteBody);
	const chapterPayload = Buffer.from(request.chapterJson, 'utf8');
	const notePayload = Buffer.from(request.noteText, 'utf8');
	const newBodies = [
		{ version: chapterBody, payload: chapterPayload.toString('hex').toUpperCase() },
		{ version: noteBody, payload: notePayload.toString('hex').toUpperCase() },
	];
	newBodies.sort((left, right) => left.version - right.version);

	function expectedLink(row) {
		const link = { ...row, point_key: pointKey };
		if (row.item_id === request.chapterId) {
			link.body_version = chapterBody;
		} else if (row.item_id === request.noteId) {
			link.body_version = noteBody;
		} else if (row.item_id === request.moveId) {
			link.version = placementVersion;
		}
		return link;
	}
	const expectedLinks = activeLinks.map(expectedLink);
	assert.deepEqual(after, {
		points: [...before.points, newPoint],
		versions: [...before.versions, newPlacement],
		bodies: [...before.bodies, ...newBodies],
		links: [...before.links, ...expectedLinks],
		heads: [{ singleton: 1, active_key: pointKey }],
	});
	return {
		pointId: request.nextPoint,
		chapterBodyBytes: chapterPayload.byteLength,
		noteBodyBytes: notePayload.byteLength,
		metadata: { points: 1, versions: 1, references: activeLinks.length, heads: 1 },
	};
}

function assertVisibleGroup(path, request) {
	const reader = openSelectiveHistory(path);
	try {
		const active = reader.readActiveCatalog();
		assert.equal(active.id, request.nextPoint);
		assert.equal(active.parent, request.expectedPoint);
		const chapter = reader.readBody(active.id, request.chapterId);
		const note = reader.readBody(active.id, request.noteId);
		const moved = reader.readBody(active.id, request.moveId);
		assert.deepEqual(chapter.body, JSON.parse(request.chapterJson));
		assert.equal(note.body, request.noteText);
		assert.deepEqual(moved, reader.readBody(active.parent, request.moveId));
	} finally {
		reader.close();
	}
}

test('appends exactly two bodies, one placement and a complete point without rewriting older rows', async (t) => {
	const { path, request } = fixture(t);
	const before = reopenSnapshot(path);
	const receipt = await appendGroupedAction(path, request);
	const after = reopenSnapshot(path);
	assert.deepEqual(receipt, assertAppend(before, after, request));
	assertVisibleGroup(path, request);
});

test('a fresh reader sees only the old point during staging and rollback leaves no new rows', async (t) => {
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

	const failure = new Error('Abort the staged group');
	async function pauseAndAbort() {
		await setImmediate();
		assertAppend(before, snapshot(writer), request);
		assert.deepEqual(reopenSnapshot(path), before);
		const reader = openSelectiveHistory(path);
		try {
			assert.equal(reader.readActiveCatalog().id, request.expectedPoint);
			assert.throws(() => reader.readCatalog(request.nextPoint), /Unknown history point/);
		} finally {
			reader.close();
		}
		throw failure;
	}
	await assert.rejects(
		appendGroupedAction(path, request, pauseAndAbort),
		(error) => error === failure,
	);
	assert.deepEqual(reopenSnapshot(path), before);

	const receipt = await appendGroupedAction(path, request);
	assert.deepEqual(receipt, assertAppend(before, reopenSnapshot(path), request));
});

test('invalid grouped commands leave every row unchanged', async (t) => {
	const { path, request, alternate } = fixture(t);
	const before = reopenSnapshot(path);
	const oversizedNote = 'é'.repeat(33_000);
	const oversizedChapter = JSON.stringify({ type: 'doc', content: [{ text: oversizedNote }] });
	const cases = [
		[{ expectedPoint: alternate }, /Stale base/],
		[{ nextPoint: alternate }, /History point already exists/],
		[{ nextPoint: 123 }, /IDs must be/],
		[{ chapterId: 'missing' }, /Unknown item/],
		[{ chapterId: 'book-2' }, /not a chapter/],
		[{ noteId: 'book-2' }, /not a note/],
		[{ moveId: 'book-2' }, /not a chapter/],
		[{ destinationBookId: 'book-2-chapter-2' }, /not a book/],
		[{ moveId: request.chapterId }, /must be distinct/],
		[{ noteId: 'note-ledger' }, /not linked/],
		[{ destinationBookId: 'book-2' }, /must change the chapter parent/],
		[{ chapterJson: {} }, /chapterJson must be a string/],
		[{ chapterJson: '{' }, SyntaxError],
		[{ chapterJson: 'null' }, /chapter doc/],
		[{ chapterJson: '{"type":"paragraph","content":[]}' }, /chapter doc/],
		[{ chapterJson: '{"type":"doc","content":{}}' }, /chapter doc/],
		[{ chapterJson: oversizedChapter }, /chapterJson exceeds .* UTF-8 bytes/],
		[{ noteText: null }, /noteText must be a string/],
		[{ noteText: oversizedNote }, /noteText exceeds .* UTF-8 bytes/],
	];
	function unexpectedHook() {
		assert.fail('Invalid commands must not reach the pre-commit hook');
	}
	for (const [overrides, error] of cases) {
		await assert.rejects(
			appendGroupedAction(path, { ...request, ...overrides }, unexpectedHook),
			error,
		);
		assert.deepEqual(reopenSnapshot(path), before);
	}
});

test('Undo on a fresh connection restores the exact parent and keeps the grouped branch', async (t) => {
	const { path, request } = fixture(t);
	const before = reopenSnapshot(path);
	await appendGroupedAction(path, request);
	assertVisibleGroup(path, request);
	const saved = reopenSnapshot(path);
	assert.throws(() => undoGroupedAction(path, request.expectedPoint), /Stale base/);
	assert.deepEqual(reopenSnapshot(path), saved);

	assert.deepEqual(undoGroupedAction(path, request.nextPoint), { pointId: request.expectedPoint });
	const undone = reopenSnapshot(path);
	assert.deepEqual(undone, { ...saved, heads: before.heads });
	const reader = openSelectiveHistory(path);
	try {
		const active = reader.readActiveCatalog();
		assert.equal(active.id, request.expectedPoint);
		const retained = reader.readCatalog(request.nextPoint);
		assert.equal(retained.parent, active.id);
		assert.deepEqual(
			reader.readBody(retained.id, request.chapterId).body,
			JSON.parse(request.chapterJson),
		);
		assert.equal(reader.readBody(retained.id, request.noteId).body, request.noteText);
	} finally {
		reader.close();
	}
	await assert.rejects(appendGroupedAction(path, request), /History point already exists/);
	assert.deepEqual(reopenSnapshot(path), undone);
});

test('Undo rejects a root history point without changes', (t) => {
	const directory = mkdtempSync(join(tmpdir(), 'grouped-history-root-'));
	t.after(() => rmSync(directory, { recursive: true, force: true }));
	const path = join(directory, 'history.sqlite');
	writeSelectiveHistory(path, {
		active: 'root',
		points: [{ id: 'root', parent: null, items: [] }],
	});
	const before = reopenSnapshot(path);
	assert.throws(() => undoGroupedAction(path, 'root'), /Cannot undo a root/);
	assert.deepEqual(reopenSnapshot(path), before);
});
