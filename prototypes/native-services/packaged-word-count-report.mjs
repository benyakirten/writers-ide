const limit = 32 * 1024;
const roles = ['editor', 'consumer', 'probe'];
const routes = [
	'fixture_session',
	'fixture_report',
	'editor_capture',
	'plugin_activation',
	'plugin_request',
	'plugin_control',
	'fixture_writer',
	'fixture_display',
	'fixture_counter',
];

function requireValid(condition) {
	if (!condition) {
		throw new Error('Invalid measurement');
	}
}

const integer =
	(max, min = 0) =>
	(value) =>
		Number.isSafeInteger(value) && value >= min && value <= max;
const choice =
	(...values) =>
	(value) =>
		values.includes(value);
const nullable = (check) => (value) => value === null || check(value);
const flag = (value) => typeof value === 'boolean';
const duration = integer(75_000_000);
const bytes = integer(Number.MAX_SAFE_INTEGER);
const events = integer(65535);
const pass = integer(8, 1);
const mode = choice('live', 'recorded');

function exact(fields) {
	const entries = Object.entries(fields);
	return (value) => {
		if (!value || typeof value !== 'object' || Array.isArray(value)) {
			return false;
		}
		const keys = Object.keys(value);
		return (
			keys.length === entries.length &&
			entries.every(([key, check]) => Object.hasOwn(value, key) && check(value[key]))
		);
	};
}

function rows(max, fields, min = 0) {
	const check = exact(fields);
	return (value) =>
		Array.isArray(value) && value.length >= min && value.length <= max && value.every(check);
}

function profileFields(manuscript) {
	return manuscript ? { v: choice(2), workload: choice('manuscript') } : { v: choice(1) };
}

function editorShape(manuscript) {
	return exact({
		gestures: rows(
			2,
			{
				acceptUs: duration,
				...(manuscript ? { firstFrameUs: duration, frameGapUs: duration } : {}),
				secondFrameUs: duration,
				sendUs: duration,
				applyUs: duration,
				focused: flag,
				visible: flag,
				caret: events,
			},
			1,
		),
		frames: rows(8, { pass, maxGapUs: nullable(duration) }),
		focusChanges: events,
		visibilityChanges: events,
		staleOrder: choice('beforeApply', 'afterApply', 'none'),
	});
}
const consumer = exact({
	passes: rows(8, {
		pass,
		mode,
		reads: integer(100),
		disposeUs: duration,
		receiptUs: nullable(duration),
	}),
	abortUs: nullable(duration),
	rejectUs: nullable(duration),
});
const cancellation = exact({
	releaseUs: nullable(duration),
	cleanupUs: nullable(duration),
	disposedToCleanUs: nullable(duration),
	cleanBeforeDispose: flag,
});
function reportShape(manuscript) {
	return exact({
		...profileFields(manuscript),
		trial: choice('idle', 'active', 'cancel'),
		roles: exact({ editor: editorShape(manuscript), consumer, probe: exact({}) }),
		writes: rows(2, { workerUs: duration, settleUs: duration }, 1),
		passes: rows(8, {
			pass,
			mode,
			gitReads: integer(100),
			uploads: events,
			outcome: choice('shown', 'stale', 'abandoned'),
			trigger: choice('initial', 'edit', 'confirmation', 'stale', 'coalesced'),
		}),
		waits: rows(2, {
			write: integer(2, 1),
			pass,
			ordinal: integer(100, 1),
			waitUs: duration,
			end: choice('admitted', 'cancelled', 'stopped'),
		}),
		traffic: rows(96, {
			role: choice(...roles),
			route: choice(...routes),
			kind: choice('request', 'reply', 'error', 'notice'),
			measurement: flag,
			count: integer(65535, 1),
			bytes,
		}),
		buffers: exact({ peakStagedBytes: bytes, peakRetainedBytes: bytes, peakCopyBytes: bytes }),
		cancel: nullable(cancellation),
		checks: exact({
			roles: flag,
			writer: flag,
			selection: flag,
			counts: flag,
			publication: flag,
			drained: flag,
			cleanup: flag,
			overlap: flag,
		}),
	});
}

function validate(report, trial, manuscript) {
	const {
		roles: { editor, consumer },
		passes,
		writes,
		waits,
		cancel,
		traffic,
	} = report;
	const cancelling = trial === 'cancel';
	requireValid(cancelling === (cancel !== null));
	if (trial === 'idle') {
		requireValid(passes.length === 0 && editor.staleOrder === 'none');
	} else {
		requireValid(cancelling ? passes.length === 2 : passes.length >= 6);
	}
	requireValid(writes.length === (cancelling ? 1 : 2) && editor.gestures.length === writes.length);
	for (const [index, gesture] of editor.gestures.entries()) {
		requireValid(gesture.caret === [16, 22][index] && gesture.sendUs <= gesture.applyUs);
		if (manuscript) {
			const { acceptUs, firstFrameUs, frameGapUs, secondFrameUs } = gesture;
			requireValid(acceptUs <= firstFrameUs && firstFrameUs <= secondFrameUs);
			const difference = firstFrameUs + frameGapUs - secondFrameUs;
			requireValid(Math.abs(difference) <= 1);
		}
		requireValid(
			gesture.acceptUs <= gesture.secondFrameUs && writes[index].workerUs <= writes[index].settleUs,
		);
	}
	requireValid(editor.frames.length === passes.length && consumer.passes.length === passes.length);
	for (const [index, row] of passes.entries()) {
		const sample = consumer.passes[index];
		requireValid(
			row.pass === index + 1 && sample.pass === row.pass && editor.frames[index].pass === row.pass,
		);
		requireValid(sample.mode === row.mode);
		requireValid(
			sample.receiptUs === null
				? cancelling && row.pass === 2 && row.mode === 'recorded' && row.outcome === 'abandoned'
				: row.outcome !== 'abandoned' && sample.receiptUs >= sample.disposeUs,
		);
	}
	if (!cancelling) {
		requireValid(consumer.abortUs === null && consumer.rejectUs === null);
	} else {
		requireValid(!cancel.cleanBeforeDispose || cancel.disposedToCleanUs === null);
	}
	for (const wait of waits) {
		requireValid(wait.write <= writes.length && wait.pass <= passes.length);
	}
	requireValid(traffic.length > 0);
	const groups = new Set();
	for (const { role, route, kind, measurement } of traffic) {
		const key = [role, route, kind, measurement].join(':');
		requireValid(!groups.has(key));
		groups.add(key);
		if (route === 'fixture_session' || route === 'fixture_report') {
			requireValid(measurement);
		} else if (measurement) {
			requireValid(
				kind === 'notice' && (route === 'fixture_counter' || route === 'fixture_display'),
			);
		}
	}
}

export { choice, exact, flag, integer, mode, nullable, pass, routes };

export const diagnosticFailures = [
	'operationDeadline',
	'scenarioDeadline',
	'roleFailure',
	'rejectedReport',
	'transport',
	'retirement',
];

const snapshot = exact({
	phase: choice(
		'idle',
		'reserved',
		'offered',
		'pinned',
		'claimed',
		'paused',
		'reading',
		'disposed',
		'receipt',
		'failed',
	),
	pass: nullable(pass),
	mode: nullable(mode),
	ordinal: nullable(integer(100, 1)),
	writer: choice('absent', 'idle', 'loading', 'recording', 'closing', 'closed'),
	hintPending: flag,
	settled: integer(2),
	ownerIdle: flag,
	reported: exact({ editor: flag, consumer: flag, probe: flag }),
	lastStep: nullable(choice(...routes)),
	lastNotice: nullable(choice('start', 'cancel', 'drained', 'hint', 'result', 'capture')),
});

export function validSnapshot(value) {
	if (!snapshot(value)) {
		return false;
	}
	const { phase, pass, mode, ordinal } = value;
	return (
		(pass === null) === (mode === null) &&
		(phase === 'idle') === (pass === null) &&
		(phase === 'paused' || phase === 'reading') === (ordinal !== null)
	);
}

export function failureReader(trial, manuscript = false) {
	const failure = exact({
		...profileFields(manuscript),
		trial: choice('idle', 'active', 'cancel'),
		failure: choice(...diagnosticFailures, 'finalization'),
		native: validSnapshot,
		drained: nullable(flag),
		cleaned: nullable(flag),
	});

	return timingReader(
		'WIDE_MEASURE_FAILURE_V',
		manuscript,
		4096,
		(value) => failure(value) && value.trial === trial && value.native.lastNotice === null,
	);
}

function parse(payload, check) {
	const text = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(payload);
	let keys = 0;
	const report = JSON.parse(text, (key, value, context) => {
		if (typeof value === 'number') {
			requireValid(/^\d+$/.test(context.source));
		} else if (value && typeof value === 'object' && !Array.isArray(value)) {
			keys += Object.keys(value).length;
		}
		return value;
	});
	requireValid(check(report));
	// No allowed key or string value contains a colon. Each extra separator means
	// JSON.parse collapsed a duplicate key, including an escaped spelling.
	const separators = text.split(':').length - 1;
	requireValid(keys === separators);
	return report;
}

export function reportReader(trial, manuscript = false) {
	const shape = reportShape(manuscript);
	return timingReader('WIDE_MEASURE_V', manuscript, limit, (report) => {
		requireValid(shape(report) && report.trial === trial);
		validate(report, trial, manuscript);
		return true;
	});
}

function timingReader(stem, manuscript, limit, check) {
	const prefix = Buffer.from(stem + (manuscript ? '2 ' : '1 '));
	const other = Buffer.from(stem + (manuscript ? '1 ' : '2 '));
	return lineReader(prefix, limit, check, other);
}

// Discard unrelated lines without accumulating child logs or decoding partial UTF-8.
export function lineReader(prefix, limit, check, forbidden = null) {
	let otherMatched = 0;
	const payload = Buffer.alloc(limit + 1);
	let matched = 0;
	let size = 0;
	let seen = false;
	let invalid = false;
	function push(chunk) {
		for (const byte of chunk) {
			if (invalid) {
				return;
			}
			if (byte === 10) {
				otherMatched = 0;
				matched = 0;
				continue;
			}
			if (forbidden && otherMatched >= 0) {
				otherMatched = byte === forbidden[otherMatched] ? otherMatched + 1 : -1;
				if (otherMatched === forbidden.length) {
					invalid = true;
					return;
				}
			}
			if (matched === prefix.length) {
				if (size === payload.length) {
					invalid = true;
					return;
				}
				payload[size] = byte;
				size++;
			} else if (byte !== prefix[matched]) {
				matched = -1;
			} else {
				matched++;
				if (matched === prefix.length) {
					invalid = seen;
					seen = true;
				}
			}
		}
	}
	function finish() {
		if (payload[size - 1] === 13) {
			size--;
		}
		if (invalid || !seen || size > limit) {
			return null;
		}
		try {
			return parse(payload.subarray(0, size), check);
		} catch {
			return null;
		}
	}
	return { push, finish };
}
