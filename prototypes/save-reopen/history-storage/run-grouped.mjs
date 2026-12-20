import assert from 'node:assert/strict';
import { Buffer } from 'node:buffer';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { undoGroupedAction } from './grouped-store.mjs';
import { appendParagraph, pausedSave, withReader } from './save-experiment.mjs';
import { writeSelectiveHistory } from './selective-store.mjs';
import { createWorkload } from './workload.mjs';

const chapterId = 'book-1-chapter-5';
const noteId = 'note-map';
const moveId = 'book-1-chapter-6';
const destinationBookId = 'book-2';
const nextPoint = 'grouped-edit';

function readState(path, pointId) {
	return withReader(path, (reader) => {
		const catalog = pointId ? reader.readCatalog(pointId) : reader.readActiveCatalog();
		const chapter = reader.readBody(catalog.id, chapterId);
		const note = reader.readBody(catalog.id, noteId);
		const moved = reader.readBody(catalog.id, moveId);
		return { catalog, chapter, note, moved };
	});
}

function itemAt(catalog, id) {
	const item = catalog.items.find((candidate) => candidate.id === id);
	assert.ok(item, `Missing ${id} at ${catalog.id}`);
	return item;
}

function checkStagedWriteIsHidden(path, previous) {
	const visible = readState(path);
	assert.deepEqual(visible, previous);
	withReader(path, (reader) => {
		assert.throws(() => reader.readCatalog(nextPoint), /Unknown history point/);
		for (const id of [chapterId, noteId, moveId]) {
			assert.throws(() => reader.readBody(nextPoint, id), /No body for history point/);
		}
	});
}

function checkCommittedState(previous, saved, request) {
	assert.equal(saved.catalog.id, request.nextPoint);
	assert.equal(saved.catalog.parent, request.expectedPoint);
	const expectedChapter = JSON.parse(request.chapterJson);
	assert.deepEqual(saved.chapter.body, expectedChapter);
	assert.equal(saved.note.body, request.noteText);
	assert.deepEqual(saved.moved, previous.moved);

	const editedChapter = itemAt(saved.catalog, chapterId);
	const editedNote = itemAt(saved.catalog, noteId);
	const moved = itemAt(saved.catalog, moveId);
	assert.notEqual(editedChapter.bodyVersion, previous.chapter.version);
	assert.notEqual(editedNote.bodyVersion, previous.note.version);
	assert.notEqual(moved.version, itemAt(previous.catalog, moveId).version);
	assert.equal(moved.bodyVersion, previous.moved.version);
	const destinationItems = previous.catalog.items.filter(
		({ parentId }) => parentId === destinationBookId,
	);
	const end = Math.max(-1, ...destinationItems.map(({ position }) => position)) + 1;
	function expectedItem(item) {
		if (item.id === chapterId) {
			return { ...item, bodyVersion: saved.chapter.version };
		}
		if (item.id === noteId) {
			return { ...item, bodyVersion: saved.note.version };
		}
		if (item.id === moveId) {
			return { ...item, version: moved.version, parentId: destinationBookId, position: end };
		}
		return item;
	}
	const expectedCatalog = previous.catalog.items.map(expectedItem);
	assert.deepEqual(saved.catalog.items, expectedCatalog);
}

async function run(path) {
	const workload = createWorkload();
	const { pointCount, bodyCount } = writeSelectiveHistory(path, workload);
	const before = readState(path);
	const alternate = readState(path, workload.alternate);
	const revised = appendParagraph(before.chapter.body, 'The crossing is now planned for dawn.');
	const request = Object.freeze({
		expectedPoint: before.catalog.id,
		nextPoint,
		chapterId,
		chapterJson: JSON.stringify(revised),
		noteId,
		noteText: `${before.note.body}\nCheck the tide at dawn.`,
		moveId,
		destinationBookId,
	});
	const aborted = await pausedSave(path, 'grouped', request, () => {
		checkStagedWriteIsHidden(path, before);
		return 'rollback';
	});
	assert.equal(aborted.kind, 'rolled-back', aborted.reason);
	checkStagedWriteIsHidden(path, before);

	const committed = await pausedSave(path, 'grouped', request, () => {
		checkStagedWriteIsHidden(path, before);
		return 'commit';
	});
	assert.equal(committed.kind, 'committed', committed.reason);
	const { receipt } = committed;
	assert.equal(receipt.pointId, nextPoint);
	assert.equal(receipt.chapterBodyBytes, Buffer.byteLength(request.chapterJson));
	assert.equal(receipt.noteBodyBytes, Buffer.byteLength(request.noteText));
	assert.deepEqual(receipt.metadata, {
		points: 1,
		versions: 1,
		references: before.catalog.items.length,
		heads: 1,
	});
	const saved = readState(path);
	checkCommittedState(before, saved, request);

	const undo = undoGroupedAction(path, saved.catalog.id);
	assert.equal(undo.pointId, before.catalog.id);
	assert.deepEqual(readState(path), before);
	assert.deepEqual(readState(path, nextPoint), saved);
	assert.deepEqual(readState(path, workload.alternate), alternate);

	console.log(`Seeded ${pointCount} points and ${bodyCount} bodies.`);
	console.log('The paused and rolled-back writes exposed none of the grouped changes.');
	console.table({
		'edited chapter body bytes': receipt.chapterBodyBytes,
		'edited note body bytes': receipt.noteBodyBytes,
		'moved chapter body bytes added': 0,
		'new placement metadata rows': receipt.metadata.versions,
		'new history points': receipt.metadata.points,
		'new item references': receipt.metadata.references,
	});
	console.log(
		'A fresh open restored all three edits. One Undo restored the parent; both the saved and older alternate points remained readable.',
	);
}

const directory = mkdtempSync(join(tmpdir(), 'wide-grouped-history-'));
try {
	await run(join(directory, 'history.sqlite3'));
} finally {
	rmSync(directory, { recursive: true, force: true });
}
