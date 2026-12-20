import assert from 'node:assert/strict';
import { Buffer } from 'node:buffer';
import { fork } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { openSelectiveHistory, writeSelectiveHistory } from './selective-store.mjs';
import { createWorkload } from './workload.mjs';

const writerScript = fileURLToPath(new URL('./incremental-writer.mjs', import.meta.url));

async function pausedSave(path, request, onStaged) {
	const writer = fork(writerScript, [path], { execArgv: [] });
	const closed = new Promise((resolve) => writer.once('close', (code) => resolve(code)));
	const signal = AbortSignal.timeout(5000);
	function stopWriter() {
		writer.kill();
	}
	signal.addEventListener('abort', stopWriter, { once: true });
	let finished = false;
	try {
		const staged = once(writer, 'message', { signal });
		writer.send(request);
		const [notice] = await staged;
		assert.equal(notice.kind, 'staged', notice.reason);
		const decision = onStaged();
		const outcome = once(writer, 'message', { signal });
		writer.send({ kind: decision });
		const [result] = await outcome;
		assert.equal(await closed, 0);
		finished = true;
		return result;
	} finally {
		signal.removeEventListener('abort', stopWriter);
		if (!finished) {
			stopWriter();
			await closed;
		}
	}
}

function withReader(path, read) {
	const reader = openSelectiveHistory(path);
	try {
		return read(reader);
	} finally {
		reader.close();
	}
}

function checkActive(reader, pointId, itemId, content) {
	const catalog = reader.readActiveCatalog();
	assert.equal(catalog.id, pointId);
	const chapter = reader.readBody(catalog.id, itemId);
	assert.deepEqual(chapter.body, content);
	return catalog;
}

function checkHidden(path, { expectedPoint, nextPoint, itemId }, expectedBody) {
	withReader(path, (reader) => {
		checkActive(reader, expectedPoint, itemId, expectedBody);
		assert.throws(() => reader.readCatalog(nextPoint), /Unknown history point/);
		assert.throws(() => reader.readBody(nextPoint, itemId), /No body for history point/);
	});
}

function appendParagraph(chapter, text) {
	const paragraph = { type: 'paragraph', content: [{ type: 'text', text }] };
	const blocks = [...chapter.content, paragraph];
	return { ...chapter, content: blocks };
}

function capture(expectedPoint, nextPoint, itemId, chapter) {
	const chapterJson = JSON.stringify(chapter);
	return Object.freeze({ expectedPoint, nextPoint, itemId, chapterJson });
}

async function run(path) {
	const workload = createWorkload();
	const { pointCount, bodyCount } = writeSelectiveHistory(path, workload);
	const before = statSync(path).size;
	const originalPoint = workload.points.find(({ id }) => id === workload.active);
	const chapter = originalPoint.items.find(({ kind }) => kind === 'chapter');
	const { id: itemId, content: original } = chapter;
	const previousCatalog = withReader(path, (reader) =>
		checkActive(reader, workload.active, itemId, original),
	);
	const captured = appendParagraph(original, 'This paragraph was present when Save was requested.');
	let draft = captured;
	const first = capture(workload.active, 'incremental-commit', itemId, draft);
	const committed = await pausedSave(path, first, () => {
		draft = appendParagraph(draft, 'This paragraph was written while the transaction was paused.');
		checkHidden(path, first, original);
		return 'commit';
	});
	assert.equal(committed.kind, 'committed', committed.reason);
	const { receipt } = committed;
	assert.deepEqual(receipt.metadata, {
		points: 1,
		versions: 1,
		references: previousCatalog.items.length,
		heads: 1,
	});
	assert.equal(receipt.bodyBytes, Buffer.byteLength(first.chapterJson));
	assert.notDeepEqual(draft, captured);
	const afterCommit = statSync(path).size;

	withReader(path, (reader) => {
		const next = checkActive(reader, first.nextPoint, itemId, captured);
		assert.equal(next.parent, originalPoint.id);
		const expectedItems = previousCatalog.items.map((item) =>
			item.id === itemId ? { ...item, version: receipt.version } : item,
		);
		assert.deepEqual(next.items, expectedItems);
	});

	const second = capture(first.nextPoint, 'incremental-rollback', itemId, draft);
	const rejected = await pausedSave(path, second, () => {
		checkHidden(path, second, captured);
		return 'rollback';
	});
	assert.equal(rejected.kind, 'rolled-back', rejected.reason);
	assert.match(rejected.reason, /Injected pre-commit failure/);
	checkHidden(path, second, captured);
	const afterRollback = statSync(path).size;

	const alternate = workload.points.find(({ id }) => id === workload.alternate);
	const older = alternate.items.find(({ id }) => id === itemId);
	withReader(path, (reader) => {
		assert.deepEqual(reader.readCatalog(workload.active), previousCatalog);
		assert.deepEqual(reader.readBody(workload.active, itemId).body, original);
		assert.deepEqual(reader.readBody(alternate.id, itemId).body, older.content);
	});

	console.log(`Seeded ${pointCount} points and ${bodyCount} bodies; edited ${itemId}.`);
	console.log('A fresh reader saw the previous point while each write was paused.');
	console.log(
		'Commit exposed only the captured edit. Rollback left the prior save and both older versions readable.',
	);
	console.table({
		'new chapter UTF-8 bytes': receipt.bodyBytes,
		'new item version metadata rows': receipt.metadata.versions,
		'new history point rows': receipt.metadata.points,
		'new point-to-version reference rows': receipt.metadata.references,
		'active head rows updated': receipt.metadata.heads,
	});
	console.log(
		`Main SQLite file bytes: ${before} seeded; ${afterCommit} after commit; ${afterRollback} after rollback.`,
	);
	console.log(
		'Row counts exclude index maintenance. File sizes exclude the temporary rollback journal.',
	);
}

const directory = mkdtempSync(join(tmpdir(), 'wide-incremental-history-'));
try {
	await run(join(directory, 'history.sqlite3'));
} finally {
	rmSync(directory, { recursive: true, force: true });
}
