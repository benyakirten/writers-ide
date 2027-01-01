import assert from 'node:assert/strict';
import { existsSync, mkdirSync, rmdirSync } from 'node:fs';
import { mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import { test } from 'node:test';
import {
	diagnosticReader,
	runDiagnostic,
	saveDiagnostic,
} from './diagnose-packaged-word-count.mjs';
import { fakeChild, fixture } from './packaged-word-count-fixture.mjs';

const prefix = 'WIDE_DIAGNOSTIC_V1 ';
const measure = (report = fixture('active')) => `WIDE_MEASURE_V1 ${JSON.stringify(report)}\n`;
const line = (report) => `${prefix}${JSON.stringify(report)}\n`;

function snapshot() {
	return {
		v: 1,
		trial: 'active',
		failure: 'operationDeadline',
		native: {
			phase: 'paused',
			pass: 8,
			mode: 'recorded',
			ordinal: 100,
			writer: 'recording',
			hintPending: true,
			settled: 1,
			ownerIdle: false,
			reported: { editor: false, consumer: false, probe: true },
			lastStep: 'plugin_request',
			lastNotice: 'capture',
		},
		roles: {
			editor: { step: 1, phase: 'checkpoint', pass: 8, ordinal: null },
			consumer: { step: 64, phase: 'read', pass: 8, ordinal: 100 },
			probe: null,
		},
		drained: false,
		cleaned: null,
	};
}

function success() {
	const report = snapshot();
	report.failure = null;
	report.drained = true;
	report.cleaned = true;
	report.roles = { editor: null, consumer: null, probe: null };
	report.native = {
		phase: 'idle',
		pass: null,
		mode: null,
		ordinal: null,
		writer: 'closed',
		hintPending: false,
		settled: 2,
		ownerIdle: true,
		reported: { editor: true, consumer: true, probe: true },
		lastStep: 'fixture_report',
		lastNotice: 'drained',
	};
	return report;
}

function read(output) {
	const reader = diagnosticReader();
	const data = Buffer.from(output);
	for (let i = 0; i < data.length; i += 7) {
		reader.push(data.subarray(i, i + 7));
	}
	return reader.finish();
}

test('one bounded diagnostic across chunks, with unrelated logs discarded', () => {
	const report = snapshot();
	const json = JSON.stringify(report);
	const full = prefix + json.padEnd(4096);
	assert.deepEqual(read(`private ${full}\n${full}\r\n${'x'.repeat(50000)}`), report);
	for (const output of [
		'',
		json,
		prefix + json.slice(0, -1),
		full + ' \n',
		line(report) + line(report),
		line(report) + prefix + '{',
		prefix + '{}\n' + line(report),
		prefix + json.replace('"v":1', '"v":1.00000000000000001'),
		prefix + json.replace('"step":1', '"st\\u0065p":3,"step":1'),
		Buffer.concat([Buffer.from(prefix + json), Buffer.from([255, 10])]),
	]) {
		assert.equal(read(output), null);
	}
});

test('only fixed native names, bounded numbers, flags and exact fields survive', () => {
	for (const failure of [
		'operationDeadline',
		'scenarioDeadline',
		'roleFailure',
		'rejectedReport',
		'transport',
		'retirement',
	]) {
		const report = snapshot();
		report.failure = failure;
		report.native.lastStep = null;
		report.native.lastNotice = null;
		report.drained = null;
		assert.deepEqual(read(line(report)), report);
	}
	for (const patch of [
		{ v: 2 },
		{ trial: 'idle' },
		{ failure: 'timeout' },
		{ failure: 'finalization' },
		{ native: null },
		{ roles: {} },
		{ drained: 1 },
		{ cleaned: 'true' },
		{ path: 'private' },
	]) {
		assert.equal(read(line({ ...snapshot(), ...patch })), null);
	}
	for (const patch of [
		{ phase: 'read' },
		{ pass: 0 },
		{ pass: 9 },
		{ mode: 'saved' },
		{ ordinal: 0 },
		{ ordinal: 101 },
		{ writer: 'paused' },
		{ settled: -1 },
		{ settled: 3 },
		{ ownerIdle: null },
		{ hintPending: 1 },
		{ reported: { editor: true, consumer: false, probe: 1 } },
		{ lastStep: 'read' },
		{ lastNotice: 'receipt' },
		{ session: 'private' },
		{ lastStep: undefined },
	]) {
		const report = snapshot();
		Object.assign(report.native, patch);
		assert.equal(read(line(report)), null);
	}
});

test('role-specific markers require pass and ordinal only for the corresponding waits', () => {
	for (const [role, phase, pass, ordinal] of [
		['editor', 'checkpoint', 1, null],
		['editor', 'start', null, null],
		['consumer', 'setup', 2, null],
		['consumer', 'read', 2, 1],
		['consumer', 'dispose', 2, null],
		['consumer', 'receipt', 2, null],
		['consumer', 'hint', null, null],
		['probe', 'denials', null, null],
	]) {
		const report = snapshot();
		const marker = { step: 2, phase, pass, ordinal };
		report.roles[role] = marker;
		assert.deepEqual(read(line(report)), report);
		for (const patch of [
			{ step: 0 },
			{ step: 65 },
			{ phase: role === 'editor' ? 'hint' : 'frame' },
			{ pass: pass === null ? 1 : null },
			{ ordinal: ordinal === null ? 1 : null },
			{ pass: 9 },
			{ ordinal: 101 },
			{ session: 'private' },
			{ ordinal: undefined },
		]) {
			report.roles[role] = { ...marker, ...patch };
			assert.equal(read(line(report)), null);
		}
	}
});

async function simulate(output, code = 0, setup = () => {}) {
	const calls = [];
	function launch(_file, args, options) {
		calls.push({ args, stdio: options.stdio });
		const child = fakeChild();
		queueMicrotask(() => {
			child.stdout.write('private log\n');
			child.stdout.write(output);
			setup(child, options.env.TMPDIR);
			child.finish(code);
		});
		return child;
	}
	const result = await runDiagnostic({ launch });
	assert.deepEqual(calls, [
		{ args: ['--diagnose-word-count-active'], stdio: ['ignore', 'pipe', 'ignore'] },
	]);
	return result;
}

test('success requires independent active M5 correctness but saves no campaign data', async () => {
	const output = line(success());
	const result = await simulate(measure() + output);
	assert.deepEqual(result, {
		passed: true,
		evidence: { v: 1, exitCode: 0, timedOut: false, emptyParent: true, diagnostic: success() },
	});
	const wrong = fixture('active');
	wrong.checks.writer = false;
	const incomplete = fixture('active');
	incomplete.passes[0].gitReads--;
	for (const m5 of [
		'',
		measure(wrong),
		measure(incomplete),
		measure(fixture('idle')),
		measure() + measure(),
		'WIDE_MEASURE_V1 {',
	]) {
		const failed = await simulate(output + m5);
		assert.equal(failed.passed, false);
		assert.deepEqual(failed.evidence.diagnostic, success());
	}
	for (const patch of [
		{ writer: 'recording' },
		{ settled: 1 },
		{ ownerIdle: false },
		{ hintPending: true },
		{ reported: { editor: true, consumer: false, probe: true } },
		{ phase: 'reading' },
		{ ordinal: 1 },
	]) {
		const contradictory = success();
		Object.assign(contradictory.native, patch);
		const failed = await simulate(line(contradictory) + measure());
		assert.equal(failed.passed, false);
		assert.equal(failed.evidence.diagnostic, null);
	}
	for (const patch of [{ failure: 'transport' }, { drained: null }, { cleaned: false }]) {
		const failed = await simulate(line({ ...success(), ...patch }) + measure());
		assert.equal(failed.passed, false);
	}
});

test('diagnostic output replaces only its own file and excludes M5 and logs', async (t) => {
	const scratch = await mkdtemp(join(tmpdir(), 'wide-diagnostic-test-'));
	t.after(() => rm(scratch, { recursive: true }));
	const directory = pathToFileURL(scratch + sep);
	const campaign = new URL('word-count-packaged.json', directory);
	const output = new URL('word-count-diagnostic.json', directory);
	await writeFile(campaign, 'untouched');
	await writeFile(output, 'previous');
	const { evidence } = await simulate(line(success()) + measure());
	await saveDiagnostic(directory, evidence);
	const saved = await readFile(output, 'utf8');
	assert.deepEqual(JSON.parse(saved), evidence);
	assert.doesNotMatch(saved, /private|gestures|traffic/);
	assert.equal(await readFile(campaign, 'utf8'), 'untouched');
	const entries = await readdir(directory);
	assert.deepEqual(entries.sort(), ['word-count-diagnostic.json', 'word-count-packaged.json']);
});

test('failure retains the snapshot, not invented progress or process errors', async () => {
	const failed = await simulate(line(snapshot()), 1);
	assert.deepEqual(failed, {
		passed: false,
		evidence: { v: 1, exitCode: 1, timedOut: false, emptyParent: true, diagnostic: snapshot() },
	});
	const nonzero = await simulate(line(success()) + measure(), 1);
	assert.equal(nonzero.passed, false);
	for (const output of [
		measure(),
		measure() + prefix + '{',
		line(success()) + line(success()) + measure(),
	]) {
		const interrupted = await simulate(output);
		assert.equal(interrupted.passed, false);
		assert.equal(interrupted.evidence.diagnostic, null);
	}
	const broken = await simulate(line(success()) + measure(), 0, (child) =>
		child.stdout.emit('error', new Error('private')),
	);
	assert.equal(broken.evidence.diagnostic, null);
	const absent = await runDiagnostic({
		launch() {
			throw new Error('private');
		},
	});
	assert.deepEqual(absent, {
		passed: false,
		evidence: { v: 1, exitCode: null, timedOut: false, emptyParent: true, diagnostic: null },
	});
});

test('independent parent check fails without removing leftovers', async (t) => {
	const result = await simulate(line(success()) + measure(), 0, (_child, parent) => {
		const leftover = join(parent, 'leftover');
		mkdirSync(leftover);
		t.after(() => {
			assert.ok(existsSync(leftover));
			rmdirSync(leftover);
			rmdirSync(parent);
		});
	});
	assert.equal(result.passed, false);
	assert.equal(result.evidence.emptyParent, false);
	assert.deepEqual(result.evidence.diagnostic, success());
});

test('watchdog kills once and never treats interrupted output as a snapshot', async (t) => {
	t.mock.timers.enable({ apis: ['setTimeout'] });
	const signals = [];
	function launch() {
		const child = fakeChild();
		child.kill = (signal) => {
			signals.push(signal);
			queueMicrotask(() => child.finish(null));
		};
		queueMicrotask(() => {
			child.stdout.write(prefix + '{');
			t.mock.timers.tick(105000);
		});
		return child;
	}
	const result = await runDiagnostic({ launch });
	assert.deepEqual(signals, ['SIGKILL']);
	assert.deepEqual(result, {
		passed: false,
		evidence: { v: 1, exitCode: null, timedOut: true, emptyParent: true, diagnostic: null },
	});
});
