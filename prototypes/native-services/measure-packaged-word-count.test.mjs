import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { existsSync, mkdirSync, rmdirSync } from 'node:fs';
import { join } from 'node:path';
import { PassThrough } from 'node:stream';
import { test } from 'node:test';
import { runTrial } from './measure-packaged-word-count.mjs';
import { campaign } from './packaged-word-count-campaign.mjs';
import { reportReader } from './packaged-word-count-report.mjs';

const prefix = 'WIDE_MEASURE_V1 ';
function fixture(trial) {
	const active = trial === 'active';
	const cancelling = trial === 'cancel';
	const carets = cancelling ? [16] : [16, 22];
	const gestures = carets.map((caret) => ({
		acceptUs: 0,
		secondFrameUs: 20,
		sendUs: 1,
		applyUs: 10,
		focused: true,
		visible: true,
		caret,
	}));
	const modes = ['live', 'recorded', 'recorded', 'live', 'live', 'recorded'];
	const passes = modes.slice(0, active ? 6 : cancelling ? 2 : 0).map((mode, index) => ({
		pass: index + 1,
		mode,
		gitReads: cancelling && index === 1 ? 2 : [100, 100, 1, 1, 0, 1][index],
		uploads: mode === 'live' ? 1 : 0,
		outcome: index === 1 ? (cancelling ? 'abandoned' : 'stale') : 'shown',
		trigger: index < 2 ? 'initial' : index === 4 ? 'edit' : 'confirmation',
	}));
	const frames = passes.map(({ pass }) => ({ pass, maxGapUs: null }));
	const samples = passes.map(({ pass, mode, gitReads, outcome }) => ({
		pass,
		mode,
		reads: gitReads || 1,
		disposeUs: 1,
		receiptUs: outcome === 'abandoned' ? null : 2,
	}));
	return {
		v: 1,
		trial,
		roles: {
			editor: {
				gestures,
				frames,
				focusChanges: 0,
				visibilityChanges: 0,
				staleOrder: active ? 'afterApply' : 'none',
			},
			consumer: {
				passes: samples,
				abortUs: cancelling ? 0 : null,
				rejectUs: cancelling ? 1 : null,
			},
			probe: {},
		},
		writes: carets.map(() => ({ workerUs: 2, settleUs: 3 })),
		passes,
		waits:
			trial === 'idle'
				? []
				: [
						{
							write: 1,
							pass: 2,
							ordinal: 3,
							waitUs: 0,
							end: cancelling ? 'cancelled' : 'admitted',
						},
					],
		traffic: ['editor', 'consumer', 'probe'].map((role) => ({
			role,
			route: 'fixture_session',
			kind: 'request',
			measurement: true,
			count: 1,
			bytes: 0,
		})),
		buffers: { peakStagedBytes: 0, peakRetainedBytes: 0, peakCopyBytes: 0 },
		cancel: cancelling
			? { releaseUs: 0, cleanupUs: 1, disposedToCleanUs: null, cleanBeforeDispose: true }
			: null,
		checks: {
			roles: true,
			writer: true,
			selection: true,
			counts: true,
			publication: true,
			drained: true,
			cleanup: true,
			overlap: trial !== 'idle',
		},
	};
}

function read(text, trial = 'active') {
	const reader = reportReader(trial);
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

function fakeChild() {
	const child = new EventEmitter();
	child.pid = 123;
	child.stdout = new PassThrough();
	child.finish = (code) => {
		child.stdout.end();
		child.emit('exit', code);
		child.emit('close', code);
	};
	return child;
}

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
