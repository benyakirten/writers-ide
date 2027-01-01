import assert from 'node:assert/strict';
import { fixture, fakeChild } from './packaged-word-count-fixture.mjs';
import { existsSync, mkdirSync, readdirSync, rmdirSync } from 'node:fs';
import { mkdtemp, readFile, readdir, rm, stat, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import { test } from 'node:test';
import { manuscriptRequested, runCampaign, runTrial } from './measure-packaged-word-count.mjs';
import { campaign } from './packaged-word-count-campaign.mjs';
import { failureReader, reportReader } from './packaged-word-count-report.mjs';

const prefix = 'WIDE_MEASURE_V1 ';
function read(text, trial = 'active', manuscript = false) {
	const reader = reportReader(trial, manuscript);
	const data = Buffer.from(text);
	for (let index = 0; index < data.length; index += 13) {
		reader.push(data.subarray(index, index + 13));
	}
	return reader.finish();
}

function evidence(trial) {
	return {
		native: fixture(trial),
		exitCode: 0,
		elapsedUs: 0,
		emptyParent: true,
		memory: { native: null, webkit: null },
	};
}

test('only one bounded prefixed line survives chunking and unrelated output', () => {
	for (const trial of ['idle', 'active', 'cancel']) {
		const report = fixture(trial);
		const json = JSON.stringify(report);
		const line = prefix + json.padEnd(32768);
		assert.deepEqual(read(`ignored ${line}\n${line}\r\nignored`, trial), report);
		assert.equal(read(line + ' ', trial), null);
		assert.equal(read(`${line}\n${prefix}{}`, trial), null);
		assert.equal(read(prefix + json, trial === 'idle' ? 'active' : 'idle'), null);
	}
	const json = JSON.stringify(fixture('active'));
	for (const bad of [
		'',
		json,
		'{',
		json.replace('"v":1', '"v":1,"v":1'),
		json.replace('"reads":100', '"re\\u0061ds":0,"reads":100'),
		json.replace('"v":1', '"v":1.00000000000000001'),
	]) {
		assert.equal(read(bad === json ? bad : prefix + bad), null);
	}
});

test('rejects unsafe fields, counts, routes, ordering, timing and duplicate traffic groups', () => {
	for (const change of [
		(r) => {
			r.roles.probe.session = 'secret';
		},
		(r) => {
			r.roles.editor.frames[0].maxGapUs = 75000001;
		},
		(r) => {
			r.roles.editor.gestures[1].caret = 16;
		},
		(r) => {
			r.roles.editor.gestures[1].sendUs = 11;
		},
		(r) => {
			r.roles.consumer.passes[0].receiptUs = 0;
		},
		(r) => {
			r.roles.consumer.passes[0].reads = 0.5;
		},
		(r) => {
			r.roles.editor.visibilityChanges = 65536;
		},
		(r) => {
			delete r.roles.consumer.abortUs;
		},
		(r) => {
			r.traffic[0].role = 'count-editor';
		},
		(r) => {
			r.traffic[0].route = 'foreign';
		},
		(r) => {
			r.traffic.push(r.traffic[0]);
		},
		(r) => {
			r.traffic[0].count = 0;
		},
		(r) => {
			r.traffic[0].bytes = 2 ** 53;
		},
		(r) => {
			r.traffic[0].measurement = false;
		},
		(r) => {
			r.checks.roles = 1;
		},
		(r) => {
			r.passes[1].pass = 1;
		},
		(r) => {
			r.waits[0].ordinal = 101;
		},
		(r) => {
			r.waits.push(r.waits[0], r.waits[0]);
		},
		(r) => {
			r.cancel = {};
		},
	]) {
		const report = fixture('active');
		change(report);
		assert.equal(read(prefix + JSON.stringify(report)), null);
	}
});

test('all five pairs alternate, retain misses and negative deltas, and exclude cancellation', async () => {
	const order = [];
	let pair = 0;
	const result = await campaign({}, (trial) => {
		order.push(trial);
		const row = evidence(trial);
		const { native } = row;
		if (trial === 'active') {
			pair++;
			native.writes[1].workerUs = 0;
			native.roles.editor.gestures[0].acceptUs = pair;
			if (pair === 1) {
				native.checks.overlap = false;
				native.waits = [];
				native.passes[1].outcome = 'shown';
				native.roles.editor.staleOrder = 'none';
			}
		}
		return row;
	});
	assert.equal(
		order.join(' '),
		'idle active active idle idle active active idle idle active cancel',
	);
	assert.equal(result.v, 1);
	assert.equal('workload' in result, false);
	const keys = ['acceptUs', 'secondFrameUs', 'sendUs', 'applyUs', 'workerUs', 'settleUs'];
	assert.deepEqual(Object.keys(result.pairs[0].deltaUs[0]), keys);
	assert.deepEqual(Object.keys(result.summary.verified.active[1]), keys);
	assert.equal(result.trials[10].status, 'pass');
	assert.equal(result.trials[10].pair, null);
	assert.equal(result.trials[1].reason, 'overlap');
	assert.equal(result.pairs[0].verified, false);
	assert.equal(result.pairs[1].deltaUs[1].workerUs, -2);
	assert.deepEqual(result.summary.verified.deltaUs[0].acceptUs, {
		n: 4,
		min: 2,
		median: 3.5,
		max: 5,
	});
	assert.deepEqual(result.summary.allComplete.active[0].acceptUs, {
		n: 5,
		min: 1,
		median: 3,
		max: 5,
	});
});

test('focus and late cancellation misses continue without retries', async () => {
	const result = await campaign({}, (trial) => {
		const row = evidence(trial);
		if (trial === 'idle') {
			row.native.roles.editor.gestures[1].visible = false;
		} else if (trial === 'cancel') {
			row.native.checks.overlap = false;
			row.native.cancel.releaseUs = null;
			row.native.waits[0].end = 'admitted';
		}
		return row;
	});
	assert.equal(result.trials[0].reason, 'focus');
	assert.equal(result.trials[10].status, 'miss');
	assert.equal(result.summary.allComplete.idle[1].applyUs.n, 5);
	assert.deepEqual(result.summary.verified.idle[1].applyUs, {
		n: 0,
		min: null,
		median: null,
		max: null,
	});
});

test('failure overrides focus, leaves incomplete slots and never trusts overlap alone', async () => {
	for (const [reason, change] of [
		[
			'cleanup',
			(row) => {
				row.emptyParent = false;
			},
		],
		[
			'timeout',
			(row) => {
				row.timedOut = true;
			},
		],
		[
			'exit',
			(row) => {
				row.exitCode = 1;
			},
		],
		[
			'protocol',
			(row) => {
				row.native = null;
			},
		],
		[
			'correctness',
			(row) => {
				row.native.checks.counts = false;
			},
		],
		[
			'correctness',
			(row) => {
				row.native.waits = [];
			},
		],
		[
			'correctness',
			(row) => {
				row.native.passes[4].gitReads = 1;
			},
		],
	]) {
		let calls = 0;
		const result = await campaign({}, (trial) => {
			calls++;
			const row = evidence(trial);
			if (trial === 'active') {
				row.native.roles.editor.gestures[0].focused = false;
				change(row);
			}
			return row;
		});
		assert.equal(calls, 2);
		assert.equal(result.trials[1].reason, reason);
		assert.equal(result.trials[10].status, 'notRun');
		assert.equal(result.pairs[0].deltaUs, null);
		assert.equal(result.summary.allComplete.active[0].acceptUs.n, 0);
	}
});

test('a completed cold result can miss cancellation, but an unproven interruption fails', async () => {
	for (const interrupted of [false, true]) {
		const result = await campaign({}, (trial) => {
			const row = evidence(trial);
			if (trial === 'cancel') {
				const { native } = row;
				native.checks.overlap = false;
				native.cancel.releaseUs = null;
				native.waits = [];
				native.roles.consumer.abortUs = null;
				native.roles.consumer.rejectUs = null;
				if (!interrupted) {
					native.passes[1].gitReads = 100;
					native.passes[1].outcome = 'shown';
					native.roles.consumer.passes[1].reads = 100;
					native.roles.consumer.passes[1].receiptUs = 3;
				}
			}
			return row;
		});
		assert.equal(result.trials[10].status, interrupted ? 'fail' : 'miss');
		assert.equal(result.summary.verified.active[0].applyUs.n, 5);
	}
});

test('spawn errors and absent metrics do not leak diagnostics or become successes', async () => {
	const result = await campaign({}, (trial) =>
		runTrial(trial, {
			launch() {
				throw new Error('private detail');
			},
			sample: () => null,
		}),
	);
	assert.equal(result.trials[0].reason, 'exit');
	assert.equal(result.trials[0].emptyParent, true);
	assert.equal(result.trials[0].elapsedUs, null);
	assert.equal(result.trials[0].memory.native, null);
	assert.equal(result.trials[1].status, 'notRun');
	assert.doesNotMatch(JSON.stringify(result), /private detail/);
});

test('a slow active exit without a report is not evidence of a watchdog timeout', async () => {
	let time = 0;
	const launches = [];
	function launch(_file, args) {
		launches.push(args[0]);
		const child = fakeChild();
		queueMicrotask(() => {
			if (launches.length === 1) {
				child.stdout.write(prefix + JSON.stringify(fixture('idle')) + '\n');
				time += 4992.079;
				child.finish(0);
				return;
			}
			child.stdout.write('private detail\n');
			time += 78542.968;
			child.finish(1);
		});
		return child;
	}
	const result = await campaign({}, (trial) =>
		runTrial(trial, { launch, clock: () => time, sample: () => null }),
	);
	assert.deepEqual(launches, ['--measure-word-count-idle', '--measure-word-count-active']);
	const failed = result.trials[1];
	assert.equal(failed.elapsedUs, 78542968);
	assert.equal(failed.status, 'fail');
	assert.equal(failed.reason, 'exit');
	assert.equal(failed.native, null);
	assert.equal(failed.emptyParent, true);
	assert.ok(result.trials.slice(2).every((slot) => slot.status === 'notRun'));
	assert.ok(result.pairs.every((pair) => pair.deltaUs === null));
	assert.doesNotMatch(JSON.stringify(result), /private detail/);
});

test('external monitor samples only the launched PID and tracks gaps across failed observations', async (t) => {
	t.mock.timers.enable({ apis: ['setInterval', 'setTimeout'] });
	let time = 0;
	let parent;
	const readings = [1024, null, 4096, 2048];
	const pids = [];
	function launch(_file, args, options) {
		parent = options.env.TMPDIR;
		const child = fakeChild();
		queueMicrotask(async () => {
			assert.deepEqual(args, ['--measure-word-count-idle']);
			assert.deepEqual(options.stdio, ['ignore', 'pipe', 'ignore']);
			child.stdout.write(prefix + JSON.stringify(fixture('idle')) + '\n');
			for (let i = 0; i < 3; i++) {
				await Promise.resolve();
				time += 100;
				t.mock.timers.tick(100);
			}
			await Promise.resolve();
			child.finish(0);
		});
		return child;
	}
	const row = await runTrial('idle', {
		launch,
		clock: () => time,
		sample: (pid) => {
			pids.push(pid);
			return readings.shift();
		},
	});
	assert.deepEqual(pids, [123, 123, 123, 123]);
	assert.equal(existsSync(parent), false);
	assert.deepEqual(row.memory, {
		native: { baselineBytes: 1024, maxBytes: 4096, samples: 3, maxGapUs: 200000 },
		webkit: null,
	});
	assert.deepEqual(row.native, fixture('idle'));
	assert.equal(row.elapsedUs, 300000);
});

test('watchdog waits for exit and does not recursively delete leftovers', async (t) => {
	t.mock.timers.enable({ apis: ['setTimeout'] });
	let signal;
	let parent;
	function launch(_file, _args, options) {
		parent = options.env.TMPDIR;
		mkdirSync(join(parent, 'leftover'));
		const child = fakeChild();
		child.kill = (value) => {
			signal = value;
			queueMicrotask(() => child.finish(null));
		};
		queueMicrotask(() => t.mock.timers.tick(105000));
		return child;
	}
	const row = await runTrial('active', { launch, sample: () => null });
	t.after(() => {
		rmdirSync(join(parent, 'leftover'));
		rmdirSync(parent);
	});
	assert.equal(row.timedOut, true);
	assert.equal(signal, 'SIGKILL');
	assert.equal(row.emptyParent, false);
	assert.equal(existsSync(join(parent, 'leftover')), true);
	assert.equal(row.memory.native, null);
});

const failurePrefix = 'WIDE_MEASURE_FAILURE_V1 ';
const failureLine = (value) => failurePrefix + JSON.stringify(value) + '\n';
const measurementLine = (trial) => prefix + JSON.stringify(fixture(trial)) + '\n';

function snapshot(trial, failure = 'finalization') {
	return {
		v: 1,
		trial,
		failure,
		native: {
			phase: 'idle',
			pass: null,
			mode: null,
			ordinal: null,
			writer: 'closed',
			hintPending: false,
			settled: trial === 'cancel' ? 1 : 2,
			ownerIdle: true,
			reported: { editor: true, consumer: true, probe: true },
			lastStep: 'fixture_report',
			lastNotice: null,
		},
		drained: false,
		cleaned: null,
	};
}

function readFailure(text, trial = 'active', manuscript = false) {
	const reader = failureReader(trial, manuscript);
	const data = Buffer.from(text);
	for (let i = 0; i < data.length; i += 7) {
		reader.push(data.subarray(i, i + 7));
	}
	return reader.finish();
}

test('failure reader binds each trial, accepts seven categories and bounds only the JSON', () => {
	for (const trial of ['idle', 'active', 'cancel']) {
		for (const category of [
			'operationDeadline',
			'scenarioDeadline',
			'roleFailure',
			'rejectedReport',
			'transport',
			'retirement',
			'finalization',
		]) {
			const value = snapshot(trial, category);
			const line = failurePrefix + JSON.stringify(value).padEnd(4096);
			assert.deepEqual(readFailure(`log ${line}\n${line}\r\nmore`, trial), value);
			assert.equal(readFailure(line + ' ', trial), null);
			assert.equal(readFailure(line, trial === 'idle' ? 'active' : 'idle'), null);
		}
	}
});

test('failure reader rejects ambiguous, private and inconsistent evidence', () => {
	const value = snapshot('active');
	const line = failureLine(value);
	const reading = { phase: 'reading', pass: 8, mode: 'recorded', ordinal: 100 };
	const withNative = (patch) => ({ ...value, native: { ...value.native, ...patch } });
	assert.deepEqual(readFailure(failureLine(withNative(reading))), withNative(reading));
	for (const invalid of [
		{ ...value, failure: null },
		{ ...value, failure: 'other' },
		{ ...value, v: 2 },
		{ ...value, roles: {} },
		{ ...value, cleaned: 0 },
		{ ...value, drained: undefined },
		withNative({ session: 'secret' }),
		withNative({ lastNotice: 'start' }),
		withNative({ lastStep: 'unknown' }),
		withNative({ phase: 'paused' }),
		withNative({ ...reading, pass: 9 }),
		withNative({ ...reading, ordinal: 101 }),
		withNative({ ...reading, mode: null }),
		withNative({ ...reading, ordinal: null }),
		withNative({ ...reading, phase: 'claimed' }),
		withNative({ ...reading, phase: 'idle' }),
		withNative({ settled: 3 }),
		withNative({ reported: { editor: true } }),
	]) {
		assert.equal(readFailure(failureLine(invalid)), null);
	}
	for (const text of [
		'',
		line + line,
		line + failurePrefix + '{',
		line.replace('"v":1', '"v":1,"v":1'),
		line.replace('"v":1', '"v":1.0'),
		line.replace('idle', '�'),
	]) {
		assert.equal(readFailure(text), null);
	}
});

function simulated(output, code, interrupt = () => {}) {
	function launch() {
		const child = fakeChild();
		queueMicrotask(() => {
			child.stdout.write('private log\n');
			child.stdout.write(output);
			interrupt(child);
			child.finish(code);
		});
		return child;
	}
	return { launch, sample: () => null, clock: () => 0 };
}

test('failure and M5 lines validate independently without changing the stop rule or summary', async () => {
	const value = snapshot('active');
	const line = failureLine(value);
	const m5 = measurementLine('active');
	for (const [output, failure, native] of [
		[line + m5, value, fixture('active')],
		[m5 + line, value, fixture('active')],
		[line + prefix + '{', value, null],
		[line, value, null],
		[m5 + line + line, null, fixture('active')],
		[m5 + failurePrefix + '{', null, fixture('active')],
		[m5 + failureLine(snapshot('idle')), null, fixture('active')],
	]) {
		const row = await runTrial('active', simulated(output, 1));
		assert.deepEqual(row.failure, failure);
		assert.deepEqual(row.native, native);
		const result = await campaign({}, (trial) => (trial === 'idle' ? evidence(trial) : row));
		const baseline = await campaign({}, (trial) =>
			trial === 'idle' ? evidence(trial) : { ...evidence(trial), native, exitCode: 1 },
		);
		assert.deepEqual(result, baseline);
		assert.equal(result.trials[1].reason, 'exit');
	}
});

test('failure evidence requires an uninterrupted stream and a nonzero numeric exit', async (t) => {
	t.mock.timers.enable({ apis: ['setTimeout'] });
	const output = measurementLine('idle') + failureLine(snapshot('idle'));
	for (const code of [0, null, '1']) {
		const row = await runTrial('idle', simulated(output, code));
		assert.equal(row.failure, null);
		assert.deepEqual(row.native, fixture('idle'));
	}
	for (const interrupt of [
		(child) => child.stdout.destroy(),
		(child) => child.stdout.emit('error', new Error('private')),
		(child) => child.emit('error', new Error('private')),
	]) {
		const row = await runTrial('idle', simulated(output, 1, interrupt));
		assert.equal(row.failure, null);
	}
	const row = await runTrial(
		'idle',
		simulated(output, 1, (child) => {
			child.kill = () => true;
			t.mock.timers.tick(105000);
		}),
	);
	assert.equal(row.timedOut, true);
	assert.equal(row.failure, null);
});

const manuscriptHeader = { v: 2, workload: 'manuscript' };
const manuscriptPrefix = 'WIDE_MEASURE_V2 ';
const manuscriptFailurePrefix = 'WIDE_MEASURE_FAILURE_V2 ';

function manuscriptReport(trial) {
	const report = fixture(trial);
	for (const gesture of report.roles.editor.gestures) {
		gesture.firstFrameUs = trial === 'active' ? 8 : 10;
		gesture.frameGapUs = 20 - gesture.firstFrameUs;
	}
	return { ...report, ...manuscriptHeader };
}

test('only a single explicit manuscript argument opts in', () => {
	assert.equal(manuscriptRequested([]), false);
	assert.equal(manuscriptRequested(['--manuscript']), true);
	for (const args of [
		['--manuscript', '--manuscript'],
		['--manuscript=true'],
		['--measure-manuscript-idle'],
		['--manuscript', 'active'],
	]) {
		assert.throws(() => manuscriptRequested(args));
	}
});

test('timing readers bind the exact profile and reject mixed streams in either order', () => {
	for (const [parse, smallPrefix, largePrefix, small, large, limit] of [
		[read, prefix, manuscriptPrefix, fixture('active'), manuscriptReport('active'), 32768],
		[
			readFailure,
			failurePrefix,
			manuscriptFailurePrefix,
			snapshot('active'),
			{ ...snapshot('active'), ...manuscriptHeader },
			4096,
		],
	]) {
		const v1 = smallPrefix + JSON.stringify(small) + '\n';
		const v2 = largePrefix + JSON.stringify(large).padEnd(limit) + '\r\n';
		assert.deepEqual(parse(v2, 'active', true), large);
		assert.equal(parse(v2, 'idle', true), null);
		assert.equal(
			parse(largePrefix + JSON.stringify(large).padEnd(limit + 1), 'active', true),
			null,
		);
		assert.equal(parse(v2), null);
		assert.equal(parse(v1, 'active', true), null);
		for (const mixed of [v1 + v2, v2 + v1]) {
			assert.equal(parse(mixed), null);
			assert.equal(parse(mixed, 'active', true), null);
		}
		for (const patch of [{ v: 1 }, { workload: undefined }, { workload: 'small' }]) {
			assert.equal(
				parse(largePrefix + JSON.stringify({ ...large, ...patch }), 'active', true),
				null,
			);
		}
		assert.equal(parse(smallPrefix + JSON.stringify({ ...small, workload: 'manuscript' })), null);
		assert.equal(parse(largePrefix + JSON.stringify(small), 'active', true), null);
	}
});

test('both manuscript gestures require ordered bounded intervals with at most one microsecond drift', () => {
	const report = manuscriptReport('active');
	const small = fixture('active');
	small.roles.editor.gestures = report.roles.editor.gestures;
	assert.equal(read(prefix + JSON.stringify(small)), null);
	for (const index of [0, 1]) {
		function check(patch) {
			const value = structuredClone(report);
			Object.assign(value.roles.editor.gestures[index], patch);
			return read(manuscriptPrefix + JSON.stringify(value), 'active', true);
		}
		for (const patch of [
			{ frameGapUs: 11 },
			{ frameGapUs: 13 },
			{ acceptUs: 20, firstFrameUs: 20, frameGapUs: 0 },
		]) {
			assert.ok(check(patch));
		}
		for (const patch of [
			{ firstFrameUs: undefined },
			{ frameGapUs: undefined },
			{ acceptUs: 9 },
			{ firstFrameUs: 21, frameGapUs: 0 },
			{ frameGapUs: 10 },
			{ frameGapUs: 14 },
			{ firstFrameUs: 8.5 },
			{ frameGapUs: 75000001, firstFrameUs: 0, secondFrameUs: 75000000 },
		]) {
			assert.equal(check(patch), null);
		}
	}
});

test('a wrong-profile measurement stops the campaign and never enters a pair', async () => {
	for (const manuscript of [false, true]) {
		const result = await campaign(
			{},
			(trial) => ({
				...evidence(trial),
				native: manuscript ? fixture(trial) : manuscriptReport(trial),
			}),
			manuscript,
		);
		assert.equal(result.trials[0].reason, 'protocol');
		assert.equal(result.trials[0].native, null);
		assert.equal(result.trials[1].status, 'notRun');
		assert.equal(result.pairs[0].deltaUs, null);
	}
});

test('manuscript campaigns isolate flags, paired intervals, cleanup and failure evidence', async (t) => {
	for (const fail of [false, true]) {
		const base = await temporaryResults(t);
		const flags = [];
		const failure = { ...snapshot('active'), ...manuscriptHeader };
		function launch(_file, args) {
			flags.push(args);
			const trial = args[0].slice('--measure-manuscript-'.length);
			const report = manuscriptReport(trial);
			const stopped = fail && trial === 'active';
			report.checks.cleanup = !stopped;
			let output = manuscriptPrefix + JSON.stringify(report) + '\n';
			if (stopped) {
				output += manuscriptFailurePrefix + JSON.stringify(failure) + '\n';
			}
			return simulated(output, stopped ? 1 : 0).launch();
		}
		const { result, writeError } = await runCampaign(
			base,
			{},
			{ manuscript: true, launch, sample: () => null },
		);
		assert.equal(writeError, null);
		assert.equal(result.v, 2);
		assert.equal(result.workload, 'manuscript');
		const expected = result.trials.slice(0, fail ? 2 : 11);
		assert.deepEqual(
			flags,
			expected.map(({ trial }) => [`--measure-manuscript-${trial}`]),
		);
		assert.ok(expected.every((slot) => slot.emptyParent && slot.native.workload === 'manuscript'));
		const [name] = await readdir(base);
		assert.match(name, /^word-count-manuscript-.+$/);
		const directory = new URL(name + '/', base);
		const saved = await readFile(new URL('campaign.json', directory), 'utf8');
		assert.deepEqual(JSON.parse(saved), result);
		if (fail) {
			assert.equal(result.trials[1].reason, 'cleanup');
			assert.equal(result.trials[2].status, 'notRun');
			assert.equal(result.summary.verified.deltaUs[0].frameGapUs.n, 0);
			const sidecar = await readFile(new URL('failure.json', directory), 'utf8');
			assert.deepEqual(JSON.parse(sidecar), { ...manuscriptHeader, order: 2, evidence: failure });
			continue;
		}
		assert.deepEqual(await readdir(directory), ['campaign.json']);
		assert.equal(result.trials[10].status, 'pass');
		for (const index of [0, 1]) {
			assert.equal(result.pairs[1].deltaUs[index].firstFrameUs, -2);
			assert.equal(result.pairs[1].deltaUs[index].frameGapUs, 2);
			for (const group of Object.values(result.summary)) {
				assert.equal(group.idle[index].firstFrameUs.median, 10);
				assert.equal(group.active[index].frameGapUs.median, 12);
				assert.deepEqual(group.deltaUs[index].firstFrameUs, { n: 5, min: -2, median: -2, max: -2 });
				assert.equal(group.deltaUs[index].frameGapUs.median, 2);
			}
		}
	}
});

async function temporaryResults(t) {
	const path = await mkdtemp(join(tmpdir(), 'wide results-'));
	t.after(() => rm(path, { recursive: true, force: true }));
	return pathToFileURL(path + sep);
}

test('each campaign preserves prior files and stores only the failing slot alongside M5', async (t) => {
	const base = await temporaryResults(t);
	const originals = ['word-count-packaged.json', 'word-count-diagnostic.json'];
	for (const name of originals) {
		await writeFile(new URL(name, base), 'original');
	}
	const metadata = { revision: 'a'.repeat(40) };
	const previous = new Set(originals);
	for (const stop of [2, 11, null]) {
		let calls = 0;
		function launch(_file, [flag]) {
			calls++;
			const trial = flag.slice('--measure-word-count-'.length);
			const output = measurementLine(trial) + failureLine(snapshot(trial));
			return simulated(output, calls === stop ? 1 : 0).launch();
		}
		const { result, writeError } = await runCampaign(base, metadata, {
			launch,
			sample: () => null,
			clock: () => 0,
		});
		assert.equal(writeError, null);
		assert.equal(calls, stop ?? 11);
		const entries = await readdir(base);
		const fresh = entries.filter((name) => !previous.has(name));
		assert.equal(fresh.length, 1);
		assert.match(fresh[0], /^word-count-campaign-/);
		previous.add(fresh[0]);
		const directory = new URL(fresh[0] + '/', base);
		const info = await stat(directory);
		assert.equal(info.mode & 0o077, 0);
		const files = await readdir(directory);
		assert.deepEqual(files.sort(), stop ? ['campaign.json', 'failure.json'] : ['campaign.json']);
		const saved = await readFile(new URL('campaign.json', directory), 'utf8');
		assert.deepEqual(JSON.parse(saved), result);
		assert.doesNotMatch(saved, /private log|finalization|"failure"/);
		assert.equal(result.summary.verified.active[0].acceptUs.n, stop === 2 ? 0 : 5);
		if (stop) {
			const failure = await readFile(new URL('failure.json', directory), 'utf8');
			assert.deepEqual(JSON.parse(failure), {
				v: 1,
				order: stop,
				evidence: snapshot(stop === 2 ? 'active' : 'cancel'),
			});
		}
	}
	for (const name of originals) {
		assert.equal(await readFile(new URL(name, base), 'utf8'), 'original');
	}
});

test('directory creation fails before launch and supervisor-only failures have no sidecar', async (t) => {
	const base = await temporaryResults(t);
	let calls = 0;
	function launch() {
		calls++;
		throw new Error('private');
	}
	await assert.rejects(runCampaign(new URL('missing/', base), {}, { launch }));
	assert.equal(calls, 0);
	const { result, writeError } = await runCampaign(base, {}, { launch });
	assert.equal(writeError, null);
	assert.equal(calls, 1);
	assert.equal(result.trials[0].reason, 'exit');
	const [name] = await readdir(base);
	assert.deepEqual(await readdir(new URL(name + '/', base)), ['campaign.json']);
});

test('write errors identify the file without retrying or losing an already saved campaign', async (t) => {
	for (const file of ['campaign.json', 'failure.json']) {
		const base = await temporaryResults(t);
		let calls = 0;
		let directory;
		function launch() {
			calls++;
			const [name] = readdirSync(base);
			directory = new URL(name + '/', base);
			mkdirSync(new URL(file, directory));
			return simulated(failureLine(snapshot('idle')), 1).launch();
		}
		const { result, writeError } = await runCampaign(base, {}, { launch, sample: () => null });
		assert.equal(calls, 1);
		assert.equal(writeError, file);
		assert.equal(result.trials[0].reason, 'exit');
		const entries = await readdir(directory);
		if (file === 'campaign.json') {
			assert.deepEqual(entries, ['campaign.json']);
		} else {
			assert.deepEqual(entries.sort(), ['campaign.json', 'failure.json']);
			const saved = await readFile(new URL('campaign.json', directory), 'utf8');
			assert.deepEqual(JSON.parse(saved), result);
		}
	}
});
