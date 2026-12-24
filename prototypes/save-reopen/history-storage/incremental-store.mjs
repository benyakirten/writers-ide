import { Buffer } from 'node:buffer';
import { DatabaseSync } from 'node:sqlite';

const maxChapterBytes = 64 * 1024;

function encodeChapter(chapterJson) {
	if (typeof chapterJson !== 'string') {
		throw new TypeError('chapterJson must be a string');
	}
	if (chapterJson.length > maxChapterBytes || Buffer.byteLength(chapterJson) > maxChapterBytes) {
		throw new RangeError(`chapterJson exceeds ${maxChapterBytes} UTF-8 bytes`);
	}
	const chapter = JSON.parse(chapterJson);
	if (chapter?.type !== 'doc' || !Array.isArray(chapter.content)) {
		throw new TypeError('Expected a chapter doc with a content array');
	}
	return Buffer.from(chapterJson, 'utf8');
}

function stageAppend(database, expectedPoint, nextPoint, itemId, payload) {
	const active = database
		.prepare(`
		SELECT point.point_key, point.id
		FROM history_heads AS heads
		JOIN points AS point ON point.point_key = heads.active_key
		WHERE heads.singleton = 1
	`)
		.get();
	if (active?.id !== expectedPoint) {
		throw new Error(`Stale base: active history point is not ${expectedPoint}`);
	}

	const selected = database
		.prepare(`
		SELECT link.version, metadata.kind
		FROM point_items AS link
		JOIN item_versions AS metadata ON metadata.version = link.version
		WHERE link.point_key = ? AND link.item_id = ?
	`)
		.get(active.point_key, itemId);
	if (selected === undefined) {
		throw new Error(`Unknown item at history point ${expectedPoint}: ${itemId}`);
	}
	if (selected.kind !== 'chapter') {
		throw new Error(`Item is not a chapter: ${itemId}`);
	}
	const reused = database.prepare('SELECT 1 FROM points WHERE id = ?').get(nextPoint);
	if (reused !== undefined) {
		throw new Error(`History point already exists: ${nextPoint}`);
	}

	const insertVersion = database.prepare(`
		INSERT INTO item_versions (kind, parent_id, position, title, references_json)
		SELECT kind, parent_id, position, title, references_json FROM item_versions WHERE version = ?
	`);
	const { changes: versions, lastInsertRowid: version } = insertVersion.run(selected.version);
	const insertBody = database.prepare('INSERT INTO item_bodies (payload) VALUES (?)');
	const { lastInsertRowid: bodyVersion } = insertBody.run(payload);

	const insertPoint = database.prepare('INSERT INTO points (id, parent_key) VALUES (?, ?)');
	const { changes: points, lastInsertRowid: pointKey } = insertPoint.run(
		nextPoint,
		active.point_key,
	);
	const copyLinks = database.prepare(`
		INSERT INTO point_items (point_key, item_id, ordinal, version, body_version)
		SELECT ?, item_id, ordinal,
			CASE WHEN item_id = ? THEN ? ELSE version END,
			CASE WHEN item_id = ? THEN ? ELSE body_version END
		FROM point_items WHERE point_key = ?
	`);
	const { changes: references } = copyLinks.run(
		pointKey,
		itemId,
		version,
		itemId,
		bodyVersion,
		active.point_key,
	);
	const updateHead = database.prepare(
		'UPDATE history_heads SET active_key = ? WHERE singleton = 1',
	);
	const { changes: heads } = updateHead.run(pointKey);

	return {
		pointId: nextPoint,
		version,
		bodyVersion,
		bodyBytes: payload.byteLength,
		metadata: { points, versions, references, heads },
	};
}

// The harness parent serializes the chapter. Its writer process calls this on a seeded database.
// The optional hook pauses after staging so a separate reader can check visibility before commit.
export async function appendChapterVersion(path, request, beforeCommit = () => {}) {
	const { expectedPoint, nextPoint, itemId, chapterJson } = request;
	if (
		typeof expectedPoint !== 'string' ||
		typeof nextPoint !== 'string' ||
		typeof itemId !== 'string'
	) {
		throw new TypeError('History point and item IDs must be strings');
	}
	const payload = encodeChapter(chapterJson);
	const database = new DatabaseSync(path);
	try {
		database.exec('BEGIN IMMEDIATE');
		const receipt = stageAppend(database, expectedPoint, nextPoint, itemId, payload);
		await beforeCommit();
		database.exec('COMMIT');
		return receipt;
	} catch (error) {
		if (database.isTransaction) {
			database.exec('ROLLBACK');
		}
		throw error;
	} finally {
		database.close();
	}
}
