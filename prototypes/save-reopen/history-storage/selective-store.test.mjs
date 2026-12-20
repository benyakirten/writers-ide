import assert from 'node:assert/strict';
import { Buffer } from 'node:buffer';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import test from 'node:test';
import { openSelectiveHistory, writeSelectiveHistory } from './selective-store.mjs';
import { createWorkload } from './workload.mjs';

function fixture(t) {
	const directory = mkdtempSync(join(tmpdir(), 'selective-history-'));
	t.after(() => rmSync(directory, { recursive: true, force: true }));
	const path = join(directory, 'history.sqlite');
	const workload = createWorkload({
		books: 2,
		chaptersPerBook: 3,
		paragraphsPerChapter: 4,
		editsPerBranch: 5,
	});
	return { path, workload };
}

function itemAt(point, id) {
	return point.items.find((item) => item.id === id);
}

function fetchChapter(history, point, itemId) {
	const item = itemAt(point, itemId);
	const { bodyVersion } = itemAt(history.readCatalog(point.id), itemId);
	const bytes = Buffer.byteLength(JSON.stringify(item.content), 'utf8');
	const result = history.readBody(point.id, itemId);
	assert.deepEqual(result, { version: bodyVersion, bytes, body: item.content });
	return result;
}

function withDatabase(path, useDatabase) {
	const database = new DatabaseSync(path);
	try {
		return useDatabase(database);
	} finally {
		database.close();
	}
}

const chapterId = 'book-1-chapter-1';

test('catalogs preserve point ancestry and item metadata without reading bodies', (t) => {
	const { path, workload } = fixture(t);
	const knownVersions = new Map();
	let bodyCount = 0;
	for (const point of workload.points) {
		for (const item of point.items) {
			if (!knownVersions.has(item)) {
				knownVersions.set(item, knownVersions.size + 1);
				if (item.kind !== 'book') {
					bodyCount++;
				}
			}
		}
	}
	const counts = writeSelectiveHistory(path, workload);
	assert.deepEqual(counts, { pointCount: workload.points.length, bodyCount });

	const history = openSelectiveHistory(path);
	try {
		assert.deepEqual(history.readStats(), { bodyReads: 0, bodyBytes: 0 });
		const active = history.readActiveCatalog();
		assert.equal(active.id, workload.active);
		for (const point of workload.points) {
			const items = point.items.map((item) => {
				const { content: _content, text: _text, ...metadata } = item;
				const version = knownVersions.get(item);
				const bodyVersion = item.kind === 'book' ? null : version;
				return { ...metadata, version, bodyVersion };
			});
			const expected = { id: point.id, parent: point.parent, items };
			assert.deepEqual(history.readCatalog(point.id), expected);
			if (point.id === workload.active) {
				assert.deepEqual(active, expected);
			}
		}
		assert.deepEqual(history.readStats(), { bodyReads: 0, bodyBytes: 0 });
	} finally {
		history.close();
	}
});

test('fetches exactly the requested chapter version or note and counts UTF-8 bytes', (t) => {
	const { path, workload } = fixture(t);
	writeSelectiveHistory(path, workload);
	const history = openSelectiveHistory(path);
	try {
		const active = workload.points.find((point) => point.id === workload.active);
		const alternate = workload.points.find((point) => point.id === workload.alternate);
		const current = fetchChapter(history, active, chapterId);
		const historical = fetchChapter(history, alternate, chapterId);
		assert.notEqual(current.version, historical.version);
		assert.notDeepEqual(current.body, historical.body);

		const note = itemAt(alternate, 'note-map');
		const { bodyVersion } = itemAt(history.readCatalog(alternate.id), note.id);
		const bytes = Buffer.byteLength(note.text, 'utf8');
		assert.ok(bytes > note.text.length);
		assert.deepEqual(history.readBody(alternate.id, note.id), {
			version: bodyVersion,
			bytes,
			body: note.text,
		});
		assert.deepEqual(history.readStats(), {
			bodyReads: 3,
			bodyBytes: current.bytes + historical.bytes + bytes,
		});
	} finally {
		history.close();
	}
});

test('unknown points and items and books without a body do not fall back', (t) => {
	const { path, workload } = fixture(t);
	writeSelectiveHistory(path, workload);
	const history = openSelectiveHistory(path);
	try {
		assert.throws(() => history.readCatalog('unknown'), /Unknown history point/);
		assert.throws(() => history.readBody('unknown', chapterId), /No body for history point/);
		assert.throws(() => history.readBody(workload.active, 'unknown'), /No body for history point/);
		assert.throws(() => history.readBody(workload.active, 'book-1'), /No body for history point/);
		assert.deepEqual(history.readStats(), { bodyReads: 0, bodyBytes: 0 });
	} finally {
		history.close();
	}
});

test('a corrupt sibling version and a missing note do not affect catalogs or the selected chapter', (t) => {
	const { path, workload } = fixture(t);
	writeSelectiveHistory(path, workload);
	const reader = openSelectiveHistory(path);
	let activeCatalog;
	let alternateCatalog;
	try {
		activeCatalog = reader.readActiveCatalog();
		alternateCatalog = reader.readCatalog(workload.alternate);
	} finally {
		reader.close();
	}
	const corrupt = itemAt(activeCatalog, chapterId);
	const missing = itemAt(alternateCatalog, 'note-map');
	withDatabase(path, (database) => {
		const update = database.prepare('UPDATE item_bodies SET payload = ? WHERE version = ?');
		const invalidJson = Buffer.from('{');
		assert.equal(update.run(invalidJson, corrupt.bodyVersion).changes, 1);
		const remove = database.prepare('DELETE FROM item_bodies WHERE version = ?');
		assert.throws(() => remove.run(missing.bodyVersion), /FOREIGN KEY constraint failed/);
		database.exec('PRAGMA foreign_keys = OFF');
		assert.equal(remove.run(missing.bodyVersion).changes, 1);
	});

	const history = openSelectiveHistory(path);
	try {
		assert.deepEqual(history.readActiveCatalog(), activeCatalog);
		assert.deepEqual(history.readCatalog(workload.alternate), alternateCatalog);
		assert.deepEqual(history.readStats(), { bodyReads: 0, bodyBytes: 0 });
		assert.throws(() => history.readBody(workload.active, corrupt.id), SyntaxError);
		assert.throws(
			() => history.readBody(workload.alternate, missing.id),
			/No body for history point/,
		);
		assert.deepEqual(history.readStats(), { bodyReads: 0, bodyBytes: 0 });

		const alternate = workload.points.find((point) => point.id === workload.alternate);
		const { bytes } = fetchChapter(history, alternate, chapterId);
		assert.deepEqual(history.readCatalog(workload.alternate), alternateCatalog);
		assert.deepEqual(history.readStats(), { bodyReads: 1, bodyBytes: bytes });
	} finally {
		history.close();
	}
});

test('SQLite rejects metadata SQL that tries to read the body table', (t) => {
	const { path, workload } = fixture(t);
	writeSelectiveHistory(path, workload);
	withDatabase(path, (database) => {
		database.exec(`
			ALTER TABLE history_heads RENAME TO original_heads;
			CREATE VIEW history_heads AS
			SELECT singleton, active_key FROM original_heads
			WHERE EXISTS (SELECT 1 FROM item_bodies WHERE length(payload) > 0);
		`);
	});
	assert.throws(() => openSelectiveHistory(path), /access to .*item_bodies\.payload is prohibited/);
});

test('each body fetch prepares a fresh query with indexed point, item and body lookups', (t) => {
	const { path, workload } = fixture(t);
	writeSelectiveHistory(path, workload);
	const prepare = DatabaseSync.prototype.prepare;
	const bodyQueries = [];
	function recordPrepare(sql) {
		if (sql.includes('JOIN item_bodies')) {
			bodyQueries.push(sql);
		}
		return prepare.call(this, sql);
	}
	t.mock.method(DatabaseSync.prototype, 'prepare', recordPrepare);
	const history = openSelectiveHistory(path);
	try {
		history.readActiveCatalog();
		assert.equal(bodyQueries.length, 0);
		history.readBody(workload.active, chapterId);
		history.readBody(workload.alternate, chapterId);
	} finally {
		history.close();
	}
	assert.equal(bodyQueries.length, 2);
	assert.equal(bodyQueries[0], bodyQueries[1]);

	withDatabase(path, (database) => {
		const explain = prepare.call(database, `EXPLAIN QUERY PLAN ${bodyQueries[0]}`);
		const rows = explain.all(workload.active, chapterId);
		const plan = rows.map((row) => row.detail).join('\n');
		assert.match(plan, /SEARCH point USING .*INDEX .*\(id=\?\)/);
		assert.match(plan, /SEARCH link USING PRIMARY KEY \(point_key=\? AND item_id=\?\)/);
		assert.match(plan, /SEARCH body USING INTEGER PRIMARY KEY/);
		assert.doesNotMatch(plan, /\bSCAN\b/);
	});
});
