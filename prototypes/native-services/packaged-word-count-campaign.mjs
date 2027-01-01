const smallMetrics = ['acceptUs', 'secondFrameUs', 'sendUs', 'applyUs', 'workerUs', 'settleUs'];

const manuscriptMetrics = [...smallMetrics, 'firstFrameUs', 'frameGapUs'];

export function profile(manuscript) {
	return manuscript ? { v: 2, workload: 'manuscript' } : { v: 1 };
}

export function validWorkload(native) {
	const {
		trial,
		passes,
		roles: { editor, consumer },
		waits,
		checks,
		cancel,
	} = native;
	const required = Object.entries(checks);
	if (!required.every(([key, ok]) => key === 'overlap' || ok)) {
		return false;
	}
	if (trial === 'idle') {
		return !checks.overlap && !passes.length && !waits.length && editor.staleOrder === 'none';
	}
	const cancelling = trial === 'cancel';
	if (passes.length !== (cancelling ? 2 : 6)) {
		return false;
	}
	const [live, recorded] = passes;
	if (live.trigger !== 'initial' || recorded.trigger !== 'initial') {
		return false;
	}
	if (live.mode !== 'live' || live.outcome !== 'shown' || recorded.mode !== 'recorded') {
		return false;
	}
	if ((recorded.outcome === 'stale') !== (editor.staleOrder !== 'none')) {
		return false;
	}
	for (const [index, row] of passes.entries()) {
		const { reads } = consumer.passes[index];
		const interrupted = cancelling && index === 1 && row.outcome === 'abandoned';
		if (interrupted ? reads < 1 || reads >= 100 : reads !== (index < 2 ? 100 : 1)) {
			return false;
		}
		// A late cancellation can discard the reply of an already admitted Git read.
		const drained = interrupted && !checks.overlap && row.gitReads === reads + 1;
		const expectedGit = index === 4 ? 0 : reads;
		if (
			(!drained && row.gitReads !== expectedGit) ||
			(row.mode === 'recorded' && row.uploads !== 0)
		) {
			return false;
		}
	}
	const pause = waits.find((row) => row.write === 1 && row.pass === 2 && row.ordinal >= 2);
	if (cancelling) {
		if (waits.length > 1 || (waits.length && !pause)) {
			return false;
		}
		if (!checks.overlap) {
			if (
				!pause &&
				(recorded.outcome === 'abandoned' ||
					consumer.abortUs !== null ||
					consumer.rejectUs !== null)
			) {
				return false;
			}
			return pause?.end !== 'cancelled' && cancel.releaseUs === null;
		}
		return (
			pause?.end === 'cancelled' &&
			pause.ordinal === consumer.passes[1].reads + 1 &&
			recorded.outcome === 'abandoned' &&
			consumer.abortUs !== null &&
			consumer.rejectUs !== null &&
			cancel.releaseUs !== null
		);
	}
	if (waits.some((row) => row.end !== 'admitted') || recorded.outcome === 'abandoned') {
		return false;
	}
	if ((checks.overlap && !pause) || (pause && recorded.outcome !== 'stale')) {
		return false;
	}
	return (
		passes[2].mode !== passes[3].mode &&
		passes[4].mode === 'live' &&
		passes[4].uploads > 0 &&
		passes[5].mode === 'recorded' &&
		passes.slice(2).every((row) => row.outcome === 'shown')
	);
}

function failure({ timedOut, exitCode, elapsedUs, emptyParent, native }) {
	if (timedOut) {
		return 'timeout';
	}
	if (emptyParent !== true || native?.checks.cleanup === false) {
		return 'cleanup';
	}
	if (exitCode !== 0 || !Number.isSafeInteger(elapsedUs) || elapsedUs < 0) {
		return 'exit';
	}
	if (!native) {
		return 'protocol';
	}
	return validWorkload(native) ? null : 'correctness';
}

function record(slot, evidence) {
	const { exitCode, elapsedUs, emptyParent, native, memory } = evidence;
	Object.assign(slot, { exitCode, elapsedUs, emptyParent, native, memory });
	const reason = failure(evidence);
	if (reason) {
		slot.status = 'fail';
		slot.reason = reason;
	} else if (slot.trial !== 'idle' && !native.checks.overlap) {
		slot.status = 'miss';
		slot.reason = 'overlap';
	} else if (native.roles.editor.gestures.some((gesture) => !gesture.focused || !gesture.visible)) {
		slot.status = 'miss';
		slot.reason = 'focus';
	} else {
		slot.status = 'pass';
		slot.reason = null;
	}
}

function gestures(slot) {
	return slot.native.roles.editor.gestures.map((gesture, index) => ({
		...gesture,
		...slot.native.writes[index],
	}));
}

function byGesture(metrics, get) {
	return [0, 1].map((index) => {
		const result = {};
		for (const key of metrics) {
			result[key] = get(index, key);
		}
		return result;
	});
}

function stats(values) {
	const n = values.length;
	if (!n) {
		return { n, min: null, median: null, max: null };
	}
	values.sort((a, b) => a - b);
	const middle = Math.floor(n / 2);
	const median = n % 2 ? values[middle] : (values[middle - 1] + values[middle]) / 2;
	return { n, min: values[0], median, max: values[n - 1] };
}

function summarize(rows, metrics) {
	const group = {};
	for (const field of ['idle', 'active', 'deltaUs']) {
		group[field] = byGesture(metrics, (index, key) => {
			const values = rows.map((row) => row[field][index][key]);
			return stats(values);
		});
	}
	return group;
}

function plan() {
	const trials = [];
	function add(pair, trial) {
		trials.push({
			order: trials.length + 1,
			pair,
			trial,
			exitCode: null,
			elapsedUs: null,
			emptyParent: null,
			status: 'notRun',
			reason: 'stopped',
			native: null,
			memory: { native: null, webkit: null },
		});
	}
	for (let pair = 1; pair <= 5; pair++) {
		add(pair, pair % 2 ? 'idle' : 'active');
		add(pair, pair % 2 ? 'active' : 'idle');
	}
	add(null, 'cancel');
	return trials;
}

export async function campaign(environment, run, manuscript = false) {
	const metrics = manuscript ? manuscriptMetrics : smallMetrics;
	const header = profile(manuscript);
	const trials = plan();
	for (const slot of trials) {
		const evidence = await run(slot.trial);
		const { native } = evidence;
		const mixed = native && (native.v !== header.v || native.workload !== header.workload);
		record(slot, mixed ? { ...evidence, native: null } : evidence);
		if (slot.status === 'fail') {
			break;
		}
	}
	const pairs = [];
	const complete = [];
	for (let pair = 1; pair <= 5; pair++) {
		const slots = trials.filter((slot) => slot.pair === pair);
		if (!slots.every((slot) => slot.status === 'pass' || slot.status === 'miss')) {
			pairs.push({ pair, verified: false, deltaUs: null });
			continue;
		}
		const idle = gestures(slots.find((slot) => slot.trial === 'idle'));
		const active = gestures(slots.find((slot) => slot.trial === 'active'));
		const deltaUs = byGesture(metrics, (index, key) => active[index][key] - idle[index][key]);
		const verified = slots.every((slot) => slot.status === 'pass');
		pairs.push({ pair, verified, deltaUs });
		complete.push({ verified, idle, active, deltaUs });
	}
	const verified = complete.filter((row) => row.verified);
	const summary = {
		allComplete: summarize(complete, metrics),
		verified: summarize(verified, metrics),
	};
	return { ...header, environment, trials, pairs, summary };
}
