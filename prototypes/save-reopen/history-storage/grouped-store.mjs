import { Buffer } from 'node:buffer';
import { DatabaseSync } from 'node:sqlite';

const maxBodyBytes = 64 * 1024;

function validateIds(ids) {
	const valid = ids.every((id) => typeof id === 'string' && id.length > 0 && !id.includes('\0'));
	if (!valid) {
		throw new TypeError('History point and item IDs must be nonempty strings without NUL');
	}
}

function encodeBody(text, field) {
	if (typeof text !== 'string') {
		throw new TypeError(`${field} must be a string`);
	}
	if (text.length > maxBodyBytes || Buffer.byteLength(text, 'utf8') > maxBodyBytes) {
		throw new RangeError(`${field} exceeds ${maxBodyBytes} UTF-8 bytes`);
	}
	if (!text.isWellFormed()) {
		throw new TypeError(`${field} cannot be encoded losslessly as UTF-8`);
	}
	return Buffer.from(text, 'utf8');
}

function readExpectedHead(database, expectedPoint) {
	const selectHead = database.prepare(`
		SELECT point.point_key AS pointKey, point.id, parent.id AS parentId,
			point.parent_key AS parentKey
		FROM history_heads AS heads
		JOIN points AS point ON point.point_key = heads.active_key
		LEFT JOIN points AS parent ON parent.point_key = point.parent_key
		WHERE heads.singleton = 1
	`);
	const active = selectHead.get();
	if (active?.id !== expectedPoint) {
		throw new Error(`Stale base: active history point is not ${expectedPoint}`);
	}
	return active;
}

function updateHead(database, expectedKey, pointKey) {
	const update = database.prepare(`
		UPDATE history_heads SET active_key = ? WHERE singleton = 1 AND active_key = ?
	`);
	const { changes } = update.run(pointKey, expectedKey);
	if (changes !== 1) {
		throw new Error('Active history point changed');
	}
	return changes;
}

function readMoveVersion(database, active, { chapterId, noteId, moveId, destinationBookId }) {
	const selectItem = database.prepare(`
		SELECT metadata.version, metadata.kind, metadata.parent_id, metadata.references_json
		FROM point_items AS link
		JOIN item_versions AS metadata ON metadata.version = link.version
		WHERE link.point_key = ? AND link.item_id = ?
	`);
	function requireItem(id, kind) {
		const item = selectItem.get(active.pointKey, id);
		if (item === undefined) {
			throw new Error(`Unknown item at history point ${active.id}: ${id}`);
		}
		if (item.kind !== kind) {
			throw new Error(`Item is not a ${kind}: ${id}`);
		}
		return item;
	}

	const chapter = requireItem(chapterId, 'chapter');
	requireItem(noteId, 'note');
	const moved = requireItem(moveId, 'chapter');
	requireItem(destinationBookId, 'book');
	const references = JSON.parse(chapter.references_json);
	if (!Array.isArray(references) || !references.includes(noteId)) {
		throw new Error(`Note ${noteId} is not linked by chapter ${chapterId}`);
	}
	if (moved.parent_id === destinationBookId) {
		throw new Error('Move must change the chapter parent');
	}
	return moved.version;
}

function insertPlacement(database, activeKey, movedVersion, destinationBookId) {
	const selectPosition = database.prepare(`
		SELECT COALESCE(MAX(metadata.position) + 1, 0) AS position
		FROM point_items AS link
		JOIN item_versions AS metadata ON metadata.version = link.version
		WHERE link.point_key = ? AND metadata.parent_id = ?
	`);
	const { position } = selectPosition.get(activeKey, destinationBookId);
	const insertVersion = database.prepare(`
		INSERT INTO item_versions (kind, parent_id, position, title, references_json)
		SELECT kind, ?, ?, title, references_json FROM item_versions WHERE version = ?
	`);
	return insertVersion.run(destinationBookId, position, movedVersion);
}

function stageAppend(database, request, chapterPayload, notePayload) {
	const { expectedPoint, nextPoint, chapterId, noteId, moveId, destinationBookId } = request;
	const active = readExpectedHead(database, expectedPoint);
	const reused = database.prepare('SELECT 1 FROM points WHERE id = ?').get(nextPoint);
	if (reused !== undefined) {
		throw new Error(`History point already exists: ${nextPoint}`);
	}
	const movedVersion = readMoveVersion(database, active, request);
	const { changes: versions, lastInsertRowid: placementVersion } = insertPlacement(
		database,
		active.pointKey,
		movedVersion,
		destinationBookId,
	);
	const insertBody = database.prepare('INSERT INTO item_bodies (payload) VALUES (?)');
	const { lastInsertRowid: chapterBodyVersion } = insertBody.run(chapterPayload);
	const { lastInsertRowid: noteBodyVersion } = insertBody.run(notePayload);
	const insertPoint = database.prepare('INSERT INTO points (id, parent_key) VALUES (?, ?)');
	const { changes: points, lastInsertRowid: pointKey } = insertPoint.run(
		nextPoint,
		active.pointKey,
	);
	const copyLinks = database.prepare(`
		INSERT INTO point_items (point_key, item_id, ordinal, version, body_version)
		SELECT ?, item_id, ordinal,
			CASE WHEN item_id = ? THEN ? ELSE version END,
			CASE item_id WHEN ? THEN ? WHEN ? THEN ? ELSE body_version END
		FROM point_items WHERE point_key = ?
	`);
	const { changes: references } = copyLinks.run(
		pointKey,
		moveId,
		placementVersion,
		chapterId,
		chapterBodyVersion,
		noteId,
		noteBodyVersion,
		active.pointKey,
	);
	const heads = updateHead(database, active.pointKey, pointKey);
	return {
		pointId: nextPoint,
		chapterBodyBytes: chapterPayload.byteLength,
		noteBodyBytes: notePayload.byteLength,
		metadata: { points, versions, references, heads },
	};
}

export async function appendGroupedAction(path, request, beforeCommit = () => {}) {
	const {
		expectedPoint,
		nextPoint,
		chapterId,
		chapterJson,
		noteId,
		noteText,
		moveId,
		destinationBookId,
	} = request;
	const itemIds = [chapterId, noteId, moveId, destinationBookId];
	validateIds([expectedPoint, nextPoint, ...itemIds]);
	const distinctIds = new Set(itemIds);
	if (distinctIds.size !== itemIds.length) {
		throw new TypeError('Grouped action item IDs must be distinct');
	}
	const chapterPayload = encodeBody(chapterJson, 'chapterJson');
	const chapter = JSON.parse(chapterJson);
	if (chapter?.type !== 'doc' || !Array.isArray(chapter.content)) {
		throw new TypeError('Expected a chapter doc with a content array');
	}
	const notePayload = encodeBody(noteText, 'noteText');
	const action = { expectedPoint, nextPoint, chapterId, noteId, moveId, destinationBookId };

	const database = new DatabaseSync(path);
	try {
		database.exec('BEGIN IMMEDIATE');
		const receipt = stageAppend(database, action, chapterPayload, notePayload);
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

export function undoGroupedAction(path, expectedPoint) {
	validateIds([expectedPoint]);
	const database = new DatabaseSync(path);
	try {
		database.exec('BEGIN IMMEDIATE');
		const active = readExpectedHead(database, expectedPoint);
		if (active.parentKey === null) {
			throw new Error('Cannot undo a root history point');
		}
		updateHead(database, active.pointKey, active.parentKey);
		database.exec('COMMIT');
		return { pointId: active.parentId };
	} catch (error) {
		if (database.isTransaction) {
			database.exec('ROLLBACK');
		}
		throw error;
	} finally {
		database.close();
	}
}
