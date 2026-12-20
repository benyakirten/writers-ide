import assert from 'node:assert/strict';
import { Buffer } from 'node:buffer';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, statSync } from 'node:fs';
import { arch, platform, release, tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { writeSelectiveHistory } from './selective-store.mjs';
import { createWorkload } from './workload.mjs';

const samples = 5;
const readerScript = fileURLToPath(new URL('./selective-reader.mjs', import.meta.url));

function readInFreshProcess(path, alternate, chapterId) {
	const result = spawnSync(process.execPath, [readerScript, path, alternate, chapterId], {
		encoding: 'utf8',
		maxBuffer: 256 * 1024,
		timeout: 5000,
	});
	if (result.error) {
		throw result.error;
	}
	assert.equal(result.status, 0, result.stderr);
	return JSON.parse(result.stdout);
}

function checkCatalog(catalog, expected) {
	assert.equal(catalog.id, expected.id);
	assert.equal(catalog.parent, expected.parent);
	for (const { kind, version, bodyVersion } of catalog.items) {
		assert.ok(Number.isInteger(version));
		if (kind === 'book') {
			assert.equal(bodyVersion, null);
		} else {
			assert.ok(Number.isInteger(bodyVersion));
		}
	}
	const metadata = catalog.items.map(
		({ version: _version, bodyVersion: _bodyVersion, ...item }) => item,
	);
	const expectedMetadata = expected.items.map(
		({ content: _content, text: _text, ...item }) => item,
	);
	assert.deepEqual(metadata, expectedMetadata);
}

function checkChapter({ version, bytes, body }, catalog, expected) {
	const item = catalog.items.find(({ id }) => id === expected.id);
	assert.equal(version, item.bodyVersion);
	assert.deepEqual(body, expected.content);
	assert.equal(bytes, Buffer.byteLength(JSON.stringify(expected.content), 'utf8'));
}

function checkRun(sample, active, alternate, activeItem, alternateItem) {
	const activeCatalog = sample.activeCatalog.value;
	const alternateCatalog = sample.alternateCatalog.value;
	const activeChapter = sample.activeChapter.value;
	const alternateChapter = sample.alternateChapter.value;
	checkCatalog(activeCatalog, active);
	checkCatalog(alternateCatalog, alternate);
	checkChapter(activeChapter, activeCatalog, activeItem);
	checkChapter(alternateChapter, alternateCatalog, alternateItem);
	assert.notEqual(activeChapter.version, alternateChapter.version);
	assert.notDeepEqual(activeChapter.body, alternateChapter.body);
	assert.deepEqual(sample.afterStartup, { bodyReads: 0, bodyBytes: 0 });
	assert.deepEqual(sample.afterActive, { bodyReads: 1, bodyBytes: activeChapter.bytes });
	assert.deepEqual(sample.afterAlternateCatalog, sample.afterActive);
	assert.deepEqual(sample.afterAlternate, {
		bodyReads: 2,
		bodyBytes: activeChapter.bytes + alternateChapter.bytes,
	});
}

function median(values) {
	const sorted = values.toSorted((left, right) => left - right);
	return sorted[Math.floor(sorted.length / 2)].toFixed(3);
}

function run(path) {
	const workload = createWorkload();
	const active = workload.points.find(({ id }) => id === workload.active);
	const alternate = workload.points.find(({ id }) => id === workload.alternate);
	const activeItem = active.items.find(({ kind }) => kind === 'chapter');
	const alternateItem = alternate.items.find(({ id }) => id === activeItem.id);
	const { pointCount, bodyCount } = writeSelectiveHistory(path, workload);
	const { size } = statSync(path);
	const results = [];
	for (let index = 0; index < samples; index++) {
		const sample = readInFreshProcess(path, alternate.id, activeItem.id);
		checkRun(sample, active, alternate, activeItem, alternateItem);
		results.push(sample);
	}

	console.log(`Node ${process.version}; ${platform()} ${release()} ${arch()}`);
	console.log(
		`${pointCount} history points, ${active.items.length} items per point, ${bodyCount} stored body versions`,
	);
	console.log(
		`SQLite file: ${size} bytes. Chapter ${activeItem.id}: ${active.id} and ${alternate.id}.`,
	);
	console.log(
		`Median of ${samples} fresh reader processes; includes SQLite and JSON decoding, excludes process launch.`,
	);
	const first = results[0];
	console.table([
		{
			operation: 'Open reader and active catalog',
			ms: median(results.map((row) => row.startupMs)),
			'body reads': 0,
			'body bytes': 0,
		},
		{
			operation: 'Read active chapter',
			ms: median(results.map((row) => row.activeChapter.ms)),
			'body reads': 1,
			'body bytes': first.activeChapter.value.bytes,
		},
		{
			operation: 'Read older catalog',
			ms: median(results.map((row) => row.alternateCatalog.ms)),
			'body reads': 0,
			'body bytes': 0,
		},
		{
			operation: 'Read older chapter',
			ms: median(results.map((row) => row.alternateChapter.ms)),
			'body reads': 1,
			'body bytes': first.alternateChapter.value.bytes,
		},
	]);
	console.log(
		'Verified both catalogs and both versions against the generator in every fresh process.',
	);
	console.log(
		'Body bytes count payloads returned to Node, not physical disk reads. The OS cache was not cleared.',
	);
}

const directory = mkdtempSync(join(tmpdir(), 'wide-selective-history-'));
try {
	run(join(directory, 'history.sqlite3'));
} finally {
	rmSync(directory, { recursive: true, force: true });
}
