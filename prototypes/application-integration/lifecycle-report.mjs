import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';

export const LIMITS = Object.freeze({
	variants: 48,
	report: 256 * 1024,
	output: 4 * 1024 * 1024,
	trace: 512,
	entry: 2048,
	setup: 30_000,
	armed: 120_000,
	grace: 10_000,
	aggregate: 32 * 60_000,
	tick: 100,
});
export const GATES = Object.freeze([
	'renderer-crash-unverified',
	'platform-native-quit-routing-unverified',
	'desktop-execution-not-qualified',
	'navigation-coverage-unverified',
]);
export const RESULT_PREFIX = 'BUNDLED_LIFECYCLE_RESULT ';
export const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex');
const hex32 = /^[a-f0-9]{32}$/;
const hex64 = /^[a-f0-9]{64}$/;
const decimal = /^(0|[1-9][0-9]*)$/;
function check(condition, reason) {
	if (!condition) {
		throw new Error(reason);
	}
}
function fields(value, names) {
	check(value !== null && typeof value === 'object' && !Array.isArray(value), 'Expected object');
	const actual = Object.keys(value).sort().join(',');
	const expected = [...names].sort().join(',');
	check(actual === expected, 'Unknown or missing fields');
}
function text(value, max = 512) {
	check(
		typeof value === 'string' && value.length > 0 && Buffer.byteLength(value) <= max,
		'Invalid bounded text',
	);
}
function counter(value) {
	check(
		typeof value === 'string' && decimal.test(value) && value.length <= 20,
		'Noncanonical counter',
	);
	check(BigInt(value) <= 18446744073709551615n, 'Counter overflow');
}

// JSON.parse alone silently accepts duplicate keys, including escaped spellings.
export function parseStrictJson(raw, limit = LIMITS.report) {
	check(typeof raw === 'string' && Buffer.byteLength(raw) <= limit, 'JSON byte limit exceeded');
	const parsed = JSON.parse(raw);
	let index = 0;
	function space() {
		while (/\s/.test(raw[index] ?? '') && index < raw.length) {
			index++;
		}
	}
	function string() {
		const start = index;
		index++;
		while (index < raw.length) {
			const character = raw[index];
			index++;
			if (character === '\\') {
				index++;
			} else if (character === '"') {
				break;
			}
		}
		return JSON.parse(raw.slice(start, index));
	}
	function value(depth) {
		check(depth <= 64, 'JSON nesting limit exceeded');
		space();
		if (raw[index] === '{') {
			index++;
			space();
			const keys = new Set();
			while (raw[index] !== '}') {
				space();
				const key = string();
				check(!keys.has(key), 'Duplicate JSON field');
				keys.add(key);
				space();
				index++;
				value(depth + 1);
				space();
				if (raw[index] !== ',') {
					break;
				}
				index++;
			}
			index++;
		} else if (raw[index] === '[') {
			index++;
			space();
			while (raw[index] !== ']') {
				value(depth + 1);
				space();
				if (raw[index] !== ',') {
					break;
				}
				index++;
			}
			index++;
		} else if (raw[index] === '"') {
			string();
		} else {
			while (index < raw.length && !/[\s,}\]]/.test(raw[index])) {
				index++;
			}
		}
	}
	value(0);
	return parsed;
}

export function validateCatalog(value) {
	fields(value, ['schema', 'variants']);
	check(value.schema === 'writers-ide.bundled-lifecycle-catalog/1', 'Wrong catalog schema');
	check(
		Array.isArray(value.variants) &&
			value.variants.length > 0 &&
			value.variants.length <= LIMITS.variants,
		'Variant capacity exceeded',
	);
	const ids = new Set();
	const families = new Set();
	for (const row of value.variants) {
		fields(row, [
			'id',
			'family',
			'platforms',
			'manual',
			'implemented',
			'expectedDisposition',
			'assertions',
		]);
		check(
			/^l(0[1-9]|1[0-2])-[a-z0-9-]+$/.test(row.id) && row.id.length <= 64 && !ids.has(row.id),
			'Invalid or duplicate variant',
		);
		ids.add(row.id);
		check(row.family === row.id.slice(0, 3).toUpperCase(), 'Wrong case family');
		families.add(row.family);
		check(
			Array.isArray(row.platforms) && row.platforms.length > 0 && row.platforms.length <= 3,
			'Invalid platforms',
		);
		const platforms = new Set(row.platforms);
		check(
			platforms.size === row.platforms.length &&
				row.platforms.every((item) => ['darwin', 'win32', 'linux'].includes(item)),
			'Invalid platforms',
		);
		check(
			typeof row.manual === 'boolean' && typeof row.implemented === 'boolean',
			'Invalid case flags',
		);
		check(
			['graceful', 'expected-incomplete'].includes(row.expectedDisposition),
			'Invalid disposition',
		);
		check(
			Array.isArray(row.assertions) && row.assertions.length > 0 && row.assertions.length <= 32,
			'Missing planned assertions',
		);
		const assertions = new Set(row.assertions);
		check(assertions.size === row.assertions.length, 'Duplicate assertion name');
		for (const name of row.assertions) {
			text(name, 128);
		}
	}
	check(families.size === 12, 'Incomplete family catalog');
	return value;
}
function freeze(value) {
	if (value && typeof value === 'object') {
		for (const child of Object.values(value)) {
			freeze(child);
		}
		Object.freeze(value);
	}
	return value;
}
export const CATALOG = freeze(
	validateCatalog(
		parseStrictJson(readFileSync(new URL('./lifecycle-cases.json', import.meta.url), 'utf8')),
	),
);

// Execution approval is independent of implementation availability.
export const SMOKE_IDS = Object.freeze([
	'l01-cancel',
	'l01-stale',
	'l01-window-control',
	'l03-fast',
	'l05-failure',
	'l05-pending',
	'l05-stall',
	'l06-front',
	'l06-native',
	'l06-destroy',
]);

export function parseLifecycleSelector(args) {
	check(Array.isArray(args) && args.every((item) => typeof item === 'string'), 'Invalid arguments');
	if (args.length === 0) {
		return null;
	}
	check(
		args.length === 1 && args[0].startsWith('--lifecycle='),
		'Lifecycle selector must be exclusive',
	);
	const selection = args[0].slice('--lifecycle='.length);
	check(
		selection === 'smoke' ||
			selection === 'all' ||
			CATALOG.variants.some((row) => row.id === selection),
		'Unknown lifecycle selector',
	);
	return selection;
}

export const PROOFS = freeze({
	'retained-acceptance-status': [
		['fixture-failpoint', 'accept-reply-withheld'],
		['native-observation', 'close-status-read'],
		['native-observation', 'close-status-read'],
	],
	'one-cleanup-attempt': [
		['fixture-failpoint', 'cleanup-delivery-held'],
		['fixture-failpoint', 'accept-reply-withheld'],
		['native-observation', 'close-status-read'],
		['native-observation', 'duplicate-accept-no-effects'],
		['native-observation', 'late-cancel-refused'],
		['native-observation', 'close-status-read'],
		['application-report', 'close-recovery-observed'],
		['fixture-failpoint', 'cleanup-delivery-released'],
	],
	'duplicate-accept-idempotent-and-late-cancel-refused': [
		['native-observation', 'close-status-read'],
		['native-observation', 'duplicate-accept-no-effects'],
		['native-observation', 'late-cancel-refused'],
		['native-observation', 'close-status-read'],
	],
	'mutation-fence-retained': [
		['application-report', 'accepted-fenced-generation'],
		['fixture-failpoint', 'accept-reply-withheld'],
		['application-report', 'close-recovery-observed'],
		['fixture-failpoint', 'cleanup-delivery-released'],
	],
	'sixty-second-hidden-interval': [
		['native-observation', 'hidden'],
		['native-observation', 'hidden-ipc-scheduled'],
		['native-observation', 'hidden-ipc-completion-sent'],
		['native-observation', 'hidden-check-released'],
	],
	'passive-timer-progress': [
		['native-observation', 'hidden'],
		['application-report', 'hidden-timer-observed'],
		['native-observation', 'hidden-check-released'],
	],
	'awaited-ipc-progress': [
		['native-observation', 'hidden'],
		['native-observation', 'hidden-ipc-scheduled'],
		['native-observation', 'hidden-ipc-completion-sent'],
		['application-report', 'hidden-ipc-observed'],
		['native-observation', 'hidden-check-released'],
	],
	'no-workspace-wake-probes': [
		['native-observation', 'hidden'],
		['native-observation', 'hidden-ipc-scheduled'],
		['native-observation', 'hidden-ipc-completion-sent'],
		['native-observation', 'hidden-check-released'],
	],
	'operator-switched-application': [
		['native-observation', 'hidden'],
		['application-report', 'operator-switched-application'],
		['native-observation', 'hidden-check-released'],
	],
	'synchronous-close-veto': [['native-hook', 'close-veto']],
	'visible-decision': [['native-observation', 'visible-decision']],
	'cancel-preserves-document': [
		['application-report', 'generated-text-hash'],
		['application-report', 'cancel'],
		['application-report', 'generated-text-hash'],
		['native-observation', 'cancelled-document-still-visible'],
	],
	'stale-acceptance-rejected': [
		['application-report', 'generated-text-hash'],
		['native-observation', 'stale-acceptance-rejected'],
	],
	'hidden-consumer-before-provider': [
		['native-observation', 'hidden'],
		['application-report', 'consumer-complete'],
		['application-report', 'provider-complete'],
	],
	'separate-graceful-barriers': [
		['native-observation', 'hidden'],
		['application-report', 'consumer-complete'],
		['application-report', 'provider-complete'],
		['native-observation', 'native-sentinel-complete'],
		['native-observation', 'destroy-requested'],
		['native-observation', 'destroy-request-returned'],
		['native-hook', 'destroyed'],
	],
	'no-status-before-fast-completion': [['native-observation', 'fast-complete-without-status']],
	'failure-requests-status-immediately': [
		['application-report', 'consumer-cleanup-failed'],
		['native-observation', 'status-requested'],
	],
	'native-five-second-status': [
		['application-report', 'accepted-fenced-generation'],
		['native-observation', 'status-requested'],
	],
	'independent-status-keep-waiting': [
		['native-observation', 'status-requested'],
		['application-report', 'keep-waiting'],
		['application-report', 'keep-waiting-observed'],
	],
	'missing-barrier-retains-owner': [['native-observation', 'missing-barrier-owner-retained']],
	'held-barrier-blocks-next-stage': {
		'l06-front': [
			['application-report', 'provider-complete'],
			['fixture-failpoint', 'gate-held'],
			['native-observation', 'held-barrier-owner-retained'],
			['fixture-failpoint', 'gate-released'],
			['native-observation', 'native-sentinel-started'],
		],
		'l06-native': [
			['native-observation', 'native-sentinel-joined'],
			['fixture-failpoint', 'gate-held'],
			['native-observation', 'held-barrier-owner-retained'],
			['fixture-failpoint', 'gate-released'],
			['native-observation', 'native-sentinel-complete'],
		],
		'l06-destroy': [
			['native-hook', 'destroyed'],
			['fixture-failpoint', 'gate-held'],
			['native-observation', 'held-barrier-owner-retained'],
			['fixture-failpoint', 'gate-released'],
			['native-observation', 'destroyed-delivered'],
		],
	},
	'keep-waiting-during-workspace-stall': [
		['application-report', 'workspace-stall-started'],
		['application-report', 'keep-waiting'],
		['application-report', 'keep-waiting-observed'],
		['application-report', 'workspace-stall-finished'],
	],
});
function sameBinding(entries, { document = true, attempt = true } = {}) {
	check(
		entries.every(
			(entry) =>
				(!document || entry.document === entries[0].document) &&
				(!attempt ||
					(entry.attempt === entries[0].attempt && entry.generation === entries[0].generation)),
		),
		'Wrong evidence binding',
	);
}
function validateProof(assertion, trace, variant) {
	fields(assertion, ['name', 'passed', 'evidence']);
	const definition = PROOFS[assertion.name];
	const expected =
		assertion.name === 'held-barrier-blocks-next-stage' ? definition[variant] : definition;
	check(
		expected &&
			assertion.passed === true &&
			Array.isArray(assertion.evidence) &&
			assertion.evidence.length === expected.length,
		'Missing assertion evidence',
	);
	const entries = assertion.evidence.map((sequence) =>
		trace.find((entry) => entry.sequence === sequence),
	);
	for (let index = 0; index < expected.length; index++) {
		const entry = entries[index];
		check(
			entry && entry.origin === expected[index][0] && entry.kind === expected[index][1],
			'Assertion lacks direct source-labelled evidence',
		);
		if (index > 0 && !(assertion.name === 'separate-graceful-barriers' && index === 6)) {
			check(
				BigInt(entry.sequence) > BigInt(entries[index - 1].sequence),
				'Reordered assertion evidence',
			);
		}
	}
	const name = assertion.name;
	if (name === 'separate-graceful-barriers') {
		check(
			BigInt(entries[6].sequence) > BigInt(entries[4].sequence),
			'Destruction preceded destroy request',
		);
		check(
			entries[5].detail === 'success is request result only',
			'Destroy request did not return the native successful result',
		);
	}
	if (name === 'cancel-preserves-document') {
		sameBinding(entries, { attempt: false });
		check(
			hex64.test(entries[0].detail) && entries[0].detail === entries[2].detail,
			'Cancel changed generated text',
		);
	} else if (name === 'keep-waiting-during-workspace-stall') {
		sameBinding(entries, { document: false });
		check(
			entries[0].document === entries[3].document &&
				entries[1].document === entries[2].document &&
				entries[0].document !== entries[1].document,
			'Stall requires distinct status caller',
		);
		check(
			BigInt(entries[2].elapsedMs) - BigInt(entries[0].elapsedMs) < 15_000n &&
				BigInt(entries[3].elapsedMs) - BigInt(entries[0].elapsedMs) <= 17_000n,
			'Status reply outside stall interval',
		);
	} else if (name === 'operator-switched-application') {
		sameBinding(entries, { document: false });
		check(
			entries[0].document === entries[2].document && entries[0].document !== entries[1].document,
			'Operator report must belong to independent status',
		);
	} else if (name === 'independent-status-keep-waiting') {
		sameBinding(entries, { document: false });
		check(
			entries[1].document === entries[2].document && entries[0].document !== entries[1].document,
			'Status is not independent',
		);
	} else {
		sameBinding(entries);
	}
	if (name === 'native-five-second-status') {
		check(
			BigInt(entries[1].elapsedMs) - BigInt(entries[0].elapsedMs) >= 5000n,
			'Status before five native seconds',
		);
	}
	if (name === 'failure-requests-status-immediately') {
		check(
			BigInt(entries[1].elapsedMs) - BigInt(entries[0].elapsedMs) <= BigInt(LIMITS.tick),
			'Failure did not request status on next scheduler tick',
		);
	}
}

export function validateLifecycleReport(raw, { variant, runId, expectedHashes, supervisor }) {
	const report = parseStrictJson(raw);
	fields(report, [
		'schema',
		'runId',
		'variant',
		'status',
		'gracefulCleanupComplete',
		'termination',
		'registryUsed',
		'realHostCleanup',
		'qualification',
		'nativeSourceSha256',
		'frontendSourceSha256',
		'assertions',
		'trace',
		'gates',
		'error',
	]);
	check(
		variant?.implemented &&
			hex32.test(runId) &&
			report.schema === 'writers-ide.bundled-lifecycle/1' &&
			report.runId === runId &&
			report.variant === variant.id,
		'Wrong lifecycle report identity',
	);
	check(
		report.status === 'passed' &&
			report.error === null &&
			report.termination === variant.expectedDisposition,
		'Failed or incorrect termination disposition',
	);
	const graceful = variant.expectedDisposition === 'graceful';
	check(
		report.gracefulCleanupComplete === graceful &&
			report.registryUsed === false &&
			report.realHostCleanup === false &&
			report.qualification === false,
		'False cleanup or qualification claim',
	);
	for (const key of ['nativeSourceSha256', 'frontendSourceSha256']) {
		check(
			typeof expectedHashes?.[key] === 'string' &&
				hex64.test(expectedHashes[key]) &&
				typeof report[key] === 'string' &&
				hex64.test(report[key]) &&
				report[key] === expectedHashes[key],
			'Stale binary or source fingerprint mismatch',
		);
	}
	check(
		supervisor?.expectedCode === (graceful ? 0 : 2) &&
			supervisor.processTreeCleaned === true &&
			supervisor.expectedCodeVerified === true &&
			supervisor.deadlineExceeded === false,
		'Missing supervisor termination proof',
	);
	check(
		Array.isArray(report.gates) && report.gates.length >= GATES.length && report.gates.length <= 32,
		'Missing qualification gates',
	);
	const gates = new Set(report.gates);
	check(
		gates.size === report.gates.length && GATES.every((gate) => gates.has(gate)),
		'Missing or duplicate qualification gate',
	);
	for (const gate of report.gates) {
		text(gate, 256);
	}
	check(
		Array.isArray(report.trace) && report.trace.length > 0 && report.trace.length <= LIMITS.trace,
		'Trace capacity exceeded',
	);
	let previous = 0n;
	for (let index = 0; index < report.trace.length; index++) {
		const entry = report.trace[index];
		fields(entry, [
			'sequence',
			'elapsedMs',
			'origin',
			'kind',
			'document',
			'attempt',
			'generation',
			'detail',
		]);
		check(
			Buffer.byteLength(JSON.stringify(entry)) <= LIMITS.entry,
			'Trace entry capacity exceeded',
		);
		counter(entry.sequence);
		counter(entry.elapsedMs);
		counter(entry.generation);
		check(
			entry.sequence === String(index + 1) && BigInt(entry.elapsedMs) >= previous,
			'Trace sequence/time reordered',
		);
		previous = BigInt(entry.elapsedMs);
		check(
			[
				'native-hook',
				'native-observation',
				'application-report',
				'fixture-failpoint',
				'operator-action',
			].includes(entry.origin),
			'Unknown trace origin',
		);
		check(
			typeof entry.document === 'string' &&
				hex32.test(entry.document) &&
				(entry.attempt === null ||
					(typeof entry.attempt === 'string' && hex32.test(entry.attempt))),
			'Invalid trace identity',
		);
		text(entry.kind, 128);
		text(entry.detail, 1800);
	}
	check(
		Array.isArray(report.assertions) && report.assertions.length === variant.assertions.length,
		'Missing or duplicate assertions',
	);
	const names = new Set();
	for (const assertion of report.assertions) {
		check(
			variant.assertions.includes(assertion.name) && !names.has(assertion.name),
			'Unknown or duplicate assertion',
		);
		names.add(assertion.name);
		validateProof(assertion, report.trace, report.variant);
	}
	validateLifecycleSemantics(report, graceful);
	return report;
}
function validateLifecycleSemantics(report, graceful) {
	const trace = report.trace;
	function unique(kind, origin) {
		const entries = trace.filter((entry) => entry.kind === kind);
		check(entries.length === 1, `Missing or duplicate ${kind}`);
		check(entries[0].origin === origin, `Wrong ${kind} origin`);
		return entries[0];
	}
	const ready = unique('workspace-ready', 'application-report');
	const accepted = unique('accepted-fenced-generation', 'application-report');
	check(
		BigInt(ready.elapsedMs) <= BigInt(LIMITS.setup) &&
			BigInt(accepted.sequence) > BigInt(ready.sequence),
		'Native setup deadline or readiness order violated',
	);
	check(
		BigInt(trace.at(-1).elapsedMs) - BigInt(ready.elapsedMs) <= BigInt(LIMITS.armed),
		'Native armed case deadline exceeded',
	);
	check(ready.document === accepted.document, 'Readiness belongs to foreign workspace');
	check(accepted.attempt !== null, 'Missing accepted attempt');
	const workspace = accepted.document;
	validateWorkspaceOneShots(report, accepted, graceful);
	const workspaceReservation = trace.filter(
		(entry) => entry.kind === 'creation-reserved' && entry.detail === 'workspace',
	);
	check(
		workspaceReservation.length === 1 &&
			workspaceReservation[0].origin === 'native-observation' &&
			workspaceReservation[0].document === workspace &&
			BigInt(workspaceReservation[0].sequence) < BigInt(ready.sequence),
		'Workspace not independently reserved before readiness',
	);
	const visibleDecision = trace.find(
		(entry) => entry.kind === 'visible-decision' && entry.origin === 'native-observation',
	);
	check(
		visibleDecision &&
			visibleDecision.attempt !== null &&
			BigInt(visibleDecision.sequence) < BigInt(accepted.sequence),
		'Visible decision did not precede acceptance',
	);
	const veto = trace.find((entry) => entry.kind === 'close-veto' && entry.origin === 'native-hook');
	check(
		veto && BigInt(veto.sequence) < BigInt(visibleDecision.sequence),
		'Native veto did not precede visible decision',
	);
	if (report.variant === 'l01-window-control') {
		check(
			!trace.some(
				(entry) =>
					entry.kind === 'programmatic-close-request' &&
					BigInt(entry.sequence) < BigInt(veto.sequence),
			),
			'Manual close was replaced by a programmatic request',
		);
	}
	const hidden = unique('hidden', 'native-observation');
	sameBinding([accepted, hidden]);
	check(
		BigInt(hidden.sequence) > BigInt(accepted.sequence) &&
			BigInt(hidden.elapsedMs) - BigInt(accepted.elapsedMs) <= 5000n,
		'Hide did not follow acceptance within lab bound',
	);
	for (const entry of trace) {
		if (
			[
				'hidden',
				'consumer-complete',
				'provider-complete',
				'native-sentinel-started',
				'native-sentinel-complete',
				'destroy-requested',
				'destroy-request-returned',
				'missing-barrier-owner-retained',
				'status-requested',
				'workspace-stall-started',
				'workspace-stall-finished',
				'consumer-cleanup-failed',
				'test-termination-permit',
				'fast-complete-without-status',
			].includes(entry.kind)
		) {
			sameBinding([accepted, entry]);
			check(BigInt(entry.sequence) > BigInt(accepted.sequence), 'Cleanup before acceptance');
		}
	}
	const permit = unique('test-termination-permit', 'fixture-failpoint');
	check(permit.sequence === trace.at(-1).sequence, 'Evidence after terminal permit');
	const statusRequests = trace.filter((entry) => entry.kind === 'status-requested');
	if (report.variant === 'l03-fast') {
		const fast = unique('fast-complete-without-status', 'native-observation');
		check(
			BigInt(fast.elapsedMs) - BigInt(accepted.elapsedMs) < 5000n &&
				statusRequests.length === 0 &&
				!trace.some((entry) => entry.detail === 'status' && entry.kind === 'creation-reserved'),
			'Fast completion exceeded threshold or created status',
		);
	}
	if (graceful) {
		const provider = unique('provider-complete', 'application-report');
		const sentinelStart = unique('native-sentinel-started', 'native-observation');
		const sentinel = unique('native-sentinel-complete', 'native-observation');
		const destroyRequest = unique('destroy-requested', 'native-observation');
		const destroyReturn = unique('destroy-request-returned', 'native-observation');
		const workspaceDestructions = trace.filter(
			(entry) => entry.kind === 'destroyed' && entry.document === workspace,
		);
		check(
			workspaceDestructions.length === 1 && workspaceDestructions[0].origin === 'native-hook',
			'Missing or duplicate actual workspace destruction',
		);
		const destroyed = workspaceDestructions[0];
		sameBinding([accepted, destroyRequest, destroyReturn, destroyed]);
		check(
			BigInt(destroyRequest.sequence) < BigInt(destroyed.sequence) &&
				BigInt(destroyRequest.sequence) < BigInt(destroyReturn.sequence),
			'Destruction callback or request return preceded destroy request',
		);
		check(
			destroyReturn.detail === 'success is request result only',
			'Destroy request did not return the native successful result',
		);
		check(
			BigInt(provider.sequence) < BigInt(sentinelStart.sequence) &&
				BigInt(sentinelStart.sequence) < BigInt(sentinel.sequence) &&
				BigInt(sentinel.sequence) < BigInt(destroyRequest.sequence),
			'Native work or destroy request preceded its barrier',
		);
		check(
			statusRequests.every(
				(entry) => BigInt(entry.elapsedMs) - BigInt(accepted.elapsedMs) >= 5000n,
			),
			'Status requested before threshold without failure or Reopen',
		);
	}
	validateRecoveryAndHidden(report, accepted, hidden);
	validateHeldBarrier(report, accepted, permit);
	validateStatusEvidence(report, accepted, graceful);
	if (!graceful) {
		check(
			!trace.some(
				(entry) =>
					[
						'consumer-complete',
						'provider-complete',
						'native-sentinel-started',
						'native-sentinel-complete',
						'destroy-requested',
						'destroy-request-returned',
					].includes(entry.kind) ||
					(entry.document === workspace && entry.kind === 'destroyed'),
			),
			'Incomplete cleanup falsely crossed missing barrier',
		);
		check(statusRequests.length === 1, 'Independent status missing');
	}
	for (const assertion of report.assertions) {
		if (
			[
				'synchronous-close-veto',
				'visible-decision',
				'cancel-preserves-document',
				'stale-acceptance-rejected',
				'separate-graceful-barriers',
				'hidden-consumer-before-provider',
				'held-barrier-blocks-next-stage',
			].includes(assertion.name)
		) {
			for (const sequence of assertion.evidence) {
				check(
					trace[Number(sequence) - 1].document === workspace,
					'Assertion belongs to foreign workspace',
				);
			}
		}
	}
}

export const SLICE_DETAILS = Object.freeze({
	'accept-reply-withheld': 'fixture-only acceptance reply withheld after native acceptance',
	'cleanup-delivery-held': 'original CleanupHost effect retained for accepted-close recovery',
	'cleanup-delivery-released':
		'original CleanupHost effect released after fenced recovery acknowledgement',
	'duplicate-accept-no-effects': 'shared model accepted duplicate with no effects',
	'late-cancel-refused': 'shared model refused Cancel after acceptance',
	'close-recovery-observed':
		'frontend reports both retained-state reads checked and local mutation fence closed',
	'hidden-ipc-scheduled': 'one delayed channel completion scheduled from confirmed native hiding',
	'hidden-ipc-completion-sent':
		'one delayed channel completion sent after sixty seconds; native workspace still hidden',
	'hidden-timer-observed':
		'frontend reports passive timer continuation; native receipt after sixty hidden seconds',
	'hidden-ipc-observed':
		'frontend reports awaited channel continuation; native receipt after sixty hidden seconds',
	'hidden-probes-ready-sent':
		'both hidden probe reports validated; registered status notified once',
	'operator-switched-application':
		'operator self-report of switching application; not native foreground identity evidence',
	'hidden-check-released':
		'both hidden continuations and required operator report received; native workspace still hidden',
});

function validateRecoveryAndHidden(report, accepted, hidden) {
	const lost = report.variant === 'l02-lost-reply';
	const sustained = ['l04-hidden', 'l04-other-application'].includes(report.variant);
	const manual = report.variant === 'l04-other-application';
	const records = new Map();
	const rules = [
		['accept-reply-withheld', 'fixture-failpoint', lost ? 1 : 0],
		['cleanup-delivery-held', 'fixture-failpoint', lost ? 1 : 0],
		['cleanup-delivery-released', 'fixture-failpoint', lost ? 1 : 0],
		['close-status-read', 'native-observation', lost ? 2 : 0],
		['duplicate-accept-no-effects', 'native-observation', lost ? 1 : 0],
		['late-cancel-refused', 'native-observation', lost ? 1 : 0],
		['close-recovery-observed', 'application-report', lost ? 1 : 0],
		['hidden-ipc-scheduled', 'native-observation', sustained ? 1 : 0],
		['hidden-ipc-completion-sent', 'native-observation', sustained ? 1 : 0],
		['hidden-timer-observed', 'application-report', sustained ? 1 : 0],
		['hidden-ipc-observed', 'application-report', sustained ? 1 : 0],
		['hidden-check-released', 'native-observation', sustained ? 1 : 0],
		['operator-switched-application', 'application-report', manual ? 1 : 0],
		['hidden-probes-ready-sent', 'native-observation', manual ? 1 : 0],
	];
	for (const [kind, origin, count] of rules) {
		const entries = report.trace.filter((entry) => entry.kind === kind);
		check(entries.length === count, `Unexpected, missing or duplicate ${kind}`);
		for (const entry of entries) {
			check(entry.origin === origin, `Wrong ${kind} origin`);
			if (kind !== 'close-status-read') {
				check(entry.detail === SLICE_DETAILS[kind], `Wrong ${kind} detail`);
			}
			sameBinding([accepted, entry], {
				document: !['operator-switched-application', 'hidden-probes-ready-sent'].includes(kind),
			});
			check(BigInt(entry.sequence) > BigInt(hidden.sequence), `${kind} before hiding`);
		}
		records.set(kind, entries);
	}
	function get(kind) {
		return records.get(kind)[0];
	}
	function before(left, right) {
		check(BigInt(left.sequence) < BigInt(right.sequence), 'Recovery or hidden evidence reordered');
	}
	const consumer = report.trace.find((entry) => entry.kind === 'consumer-complete');
	const provider = report.trace.find((entry) => entry.kind === 'provider-complete');
	if (lost || sustained) {
		before(consumer, provider);
		// These cases retain their approved catalog assertions, but cannot omit
		// the common graceful proof merely because it has no separate assertion flag.
		const evidence = PROOFS['separate-graceful-barriers'].map(([origin, kind]) => {
			const entry = report.trace.find(
				(entry) =>
					entry.kind === kind && entry.origin === origin && entry.document === accepted.document,
			);
			check(entry, `Missing common graceful evidence ${kind}`);
			return entry.sequence;
		});
		validateProof(
			{ name: 'separate-graceful-barriers', passed: true, evidence },
			report.trace,
			report.variant,
		);
	}
	if (lost) {
		const reads = records.get('close-status-read');
		for (const read of reads) {
			const state = parseStrictJson(read.detail);
			fields(state, ['outcome', 'acceptedGeneration', 'host', 'drain', 'destroyed']);
			const expected = {
				outcome: 'accepted',
				acceptedGeneration: accepted.generation,
				host: 'pending',
				drain: 'not-requested',
				destroyed: false,
			};
			check(
				Object.keys(expected).every((key) => state[key] === expected[key]),
				'Close status did not retain accepted pending cleanup',
			);
			check(read.detail === JSON.stringify(expected), 'Noncanonical close status projection');
		}
		const ordered = [
			hidden,
			get('cleanup-delivery-held'),
			get('accept-reply-withheld'),
			reads[0],
			get('duplicate-accept-no-effects'),
			get('late-cancel-refused'),
			reads[1],
			get('close-recovery-observed'),
			get('cleanup-delivery-released'),
			consumer,
		];
		for (let index = 1; index < ordered.length; index++) {
			before(ordered[index - 1], ordered[index]);
		}
	}
	if (sustained) {
		const scheduled = get('hidden-ipc-scheduled');
		const sent = get('hidden-ipc-completion-sent');
		const timer = get('hidden-timer-observed');
		const ipc = get('hidden-ipc-observed');
		const released = get('hidden-check-released');
		before(hidden, scheduled);
		before(scheduled, sent);
		before(sent, ipc);
		for (const entry of [sent, timer, ipc, released]) {
			check(
				BigInt(entry.elapsedMs) - BigInt(hidden.elapsedMs) >= 60_000n,
				'Hidden continuation before sixty native seconds',
			);
		}
		before(timer, released);
		before(ipc, released);
		before(released, consumer);
		const requested = report.trace.filter((entry) => entry.kind === 'status-requested');
		const ready = report.trace.filter((entry) => entry.kind === 'status-ready');
		check(requested.length === 1 && ready.length === 1, 'Hidden status request/readiness missing');
		before(requested[0], ready[0]);
		before(ready[0], released);
		if (manual) {
			const notification = get('hidden-probes-ready-sent');
			const operator = get('operator-switched-application');
			sameBinding([ready[0], notification, operator]);
			before(ready[0], notification);
			before(timer, notification);
			before(ipc, notification);
			before(notification, operator);
			before(ready[0], operator);
			before(timer, operator);
			before(ipc, operator);
			before(operator, released);
		}
		// During the hidden interval only the approved one-shot continuations and
		// independent status work are allowed. Unknown traffic cannot certify no wake probes.
		const allowed = new Set([
			'hidden-ipc-scheduled',
			'hidden-ipc-completion-sent',
			'hidden-timer-observed',
			'hidden-ipc-observed',
			'operator-switched-application',
			'hidden-probes-ready-sent',
			'status-requested',
			'creation-reserved',
			'creation-returned',
			'visible',
			'status-ready',
			'keep-waiting',
			'keep-waiting-observed',
			'focus-changed',
		]);
		for (const entry of report.trace) {
			if (
				BigInt(entry.sequence) > BigInt(hidden.sequence) &&
				BigInt(entry.sequence) < BigInt(released.sequence)
			) {
				check(allowed.has(entry.kind), 'Unapproved hidden probe traffic');
				if (entry.kind === 'focus-changed') {
					check(
						entry.origin === 'native-hook' && ['focused', 'unfocused'].includes(entry.detail),
						'Forged native focus observation',
					);
					check(
						[accepted.document, ready[0].document].includes(entry.document),
						'Foreign native focus observation',
					);
					sameBinding([accepted, entry], { document: false });
				}
				if (['creation-reserved', 'creation-returned', 'visible'].includes(entry.kind)) {
					check(
						entry.document !== accepted.document && entry.detail === 'status',
						'Hidden workspace shown or recreated',
					);
				}
			}
		}
	}
}

function validateWorkspaceOneShots(report, accepted, graceful) {
	const cleanupCount = graceful ? 1 : 0;
	const startup = [];
	for (const kind of ['creation-reserved', 'creation-returned', 'visible']) {
		const entries = report.trace.filter(
			(entry) => entry.kind === kind && entry.document === accepted.document,
		);
		check(entries.length === 1, `Missing or duplicate workspace ${kind}`);
		check(
			entries[0].origin === 'native-observation' && entries[0].detail === 'workspace',
			`Wrong workspace ${kind} origin or role`,
		);
		startup.push(entries[0]);
	}
	check(
		BigInt(startup[0].sequence) < BigInt(startup[1].sequence) &&
			BigInt(startup[1].sequence) < BigInt(startup[2].sequence),
		'Workspace creation evidence reordered',
	);
	const rules = [
		['consumer-complete', 'application-report', cleanupCount],
		['provider-complete', 'application-report', cleanupCount],
		['native-sentinel-started', 'native-observation', cleanupCount],
		['native-sentinel-joined', 'native-observation', cleanupCount],
		['native-sentinel-complete', 'native-observation', cleanupCount],
		['destroy-requested', 'native-observation', cleanupCount],
		['destroy-request-returned', 'native-observation', cleanupCount],
		['destroyed-delivered', 'native-observation', cleanupCount],
		['missing-barrier-owner-retained', 'native-observation', graceful ? 0 : 1],
		['consumer-cleanup-failed', 'application-report', report.variant === 'l05-failure' ? 1 : 0],
		['workspace-stall-started', 'application-report', report.variant === 'l05-stall' ? 1 : 0],
		['workspace-stall-finished', 'application-report', report.variant === 'l05-stall' ? 1 : 0],
		['fast-complete-without-status', 'native-observation', report.variant === 'l03-fast' ? 1 : 0],
	];
	// These facts belong to the accepted cleanup attempt. Close hooks, visible
	// decisions and text hashes can repeat before that attempt is accepted.
	for (const [kind, origin, count] of rules) {
		const entries = report.trace.filter((entry) => entry.kind === kind);
		check(
			entries.length === count,
			count === 0 ? `Unexpected ${kind}` : `Missing or duplicate ${kind}`,
		);
		for (const entry of entries) {
			check(entry.origin === origin, `Wrong ${kind} origin`);
			sameBinding([accepted, entry]);
			check(BigInt(entry.sequence) > BigInt(accepted.sequence), 'Cleanup before acceptance');
			for (const assertion of report.assertions) {
				const referenced = assertion.evidence.map((sequence) => report.trace[Number(sequence) - 1]);
				check(
					referenced.every((reference) => reference.kind !== kind || reference === entry),
					'Assertion does not reference the unique one-shot record',
				);
			}
		}
	}
}

function validateStatusEvidence(report, accepted, graceful) {
	const trace = report.trace;
	const requests = trace.filter((entry) => entry.kind === 'status-requested');
	check(
		requests.length <= 1 && (graceful || requests.length === 1),
		'Missing or duplicate status request',
	);
	function record(kind, origin, required, creation = false) {
		const entries = trace.filter(
			(entry) =>
				entry.kind === kind &&
				(!creation || entry.detail === 'status' || entry.document !== accepted.document),
		);
		check(
			entries.length <= 1 && (!required || entries.length === 1),
			`Missing or duplicate status ${kind}`,
		);
		if (entries.length === 0) {
			return null;
		}
		const entry = entries[0];
		check(
			entry.origin === origin && (!creation || entry.detail === 'status'),
			`Wrong status ${kind} origin or role`,
		);
		return entry;
	}
	const requested = requests[0];
	const reservation = record('creation-reserved', 'native-observation', !!requested, true);
	const created = record('creation-returned', 'native-observation', !!requested, true);
	const visible = record('visible', 'native-observation', !!requested, true);
	const ready = record('status-ready', 'application-report', !graceful);
	const keep = record('keep-waiting', 'application-report', !graceful);
	const ack = record('keep-waiting-observed', 'application-report', !graceful);
	const observations = [reservation, created, visible, ready, keep, ack].filter(
		(entry) => entry !== null,
	);
	if (!requested) {
		check(observations.length === 0, 'Unreserved status evidence without a status request');
		return;
	}
	check(requested.origin === 'native-observation', 'Wrong status request origin');
	sameBinding([accepted, requested]);
	check(reservation.document !== accepted.document, 'Status reservation is not independent');
	sameBinding([reservation, ...observations]);
	sameBinding([accepted, ...observations], { document: false });
	function before(left, right) {
		check(
			left && right && BigInt(left.sequence) < BigInt(right.sequence),
			'Status creation, readiness or interaction reordered',
		);
	}
	before(requested, reservation);
	before(reservation, created);
	before(created, visible);
	check(
		BigInt(visible.elapsedMs) - BigInt(requested.elapsedMs) <= 5000n,
		'Status native visibility missing or late',
	);
	if (ready) {
		before(visible, ready);
	}
	if (keep) {
		before(ready, keep);
	}
	if (ack) {
		before(keep, ack);
	}
	if (graceful) {
		const destroyed = trace.filter(
			(entry) => entry.kind === 'destroyed' && entry.document === reservation.document,
		);
		check(
			destroyed.length === 1 && destroyed[0].origin === 'native-hook',
			'Status window not independently destroyed',
		);
		const destroyRequested = record('status-destroy-requested', 'native-observation', true);
		const destroyReturned = record('status-destroy-request-returned', 'native-observation', true);
		sameBinding([reservation, destroyRequested, destroyReturned, destroyed[0]]);
		before(destroyRequested, destroyed[0]);
		before(destroyRequested, destroyReturned);
	}
}

function validateHeldBarrier(report, accepted, permit) {
	const details = {
		'l06-front': 'hold frontend completion delivery',
		'l06-native': 'hold joined native sentinel delivery',
		'l06-destroy': 'hold actual native Destroyed delivery to model',
	};
	const kinds = ['gate-held', 'held-barrier-owner-retained', 'gate-released'];
	const gateEntries = report.trace.filter((entry) => kinds.includes(entry.kind));
	const expectedDetail = details[report.variant];
	if (!expectedDetail) {
		check(gateEntries.length === 0, 'Unexpected barrier gate outside L06 variants');
		return;
	}
	function unique(kind, origin, detail) {
		const entries = report.trace.filter((entry) => entry.kind === kind);
		check(entries.length === 1, `Missing or duplicate ${kind}`);
		const entry = entries[0];
		check(
			entry.origin === origin && entry.detail === detail,
			`Wrong ${kind} provenance or barrier detail`,
		);
		sameBinding([accepted, entry]);
		return entry;
	}
	function before(left, right) {
		check(
			BigInt(left.sequence) < BigInt(right.sequence),
			'Held barrier outside required stage or reordered',
		);
	}
	const held = unique('gate-held', 'fixture-failpoint', expectedDetail);
	const observed = unique(
		'held-barrier-owner-retained',
		'native-observation',
		'shared model retains exact owner and missing barrier; next stage blocked',
	);
	const released = unique(
		'gate-released',
		'fixture-failpoint',
		'explicit release only after retained-owner observation',
	);
	before(held, observed);
	before(observed, released);
	before(released, permit);
	check(
		BigInt(released.elapsedMs) - BigInt(held.elapsedMs) <= 5000n,
		'Held barrier exceeded native gate deadline',
	);
	const proof = report.assertions.find(
		(assertion) => assertion.name === 'held-barrier-blocks-next-stage',
	);
	check(
		proof &&
			proof.evidence[1] === held.sequence &&
			proof.evidence[2] === observed.sequence &&
			proof.evidence[3] === released.sequence,
		'Assertion does not reference the exact held barrier group',
	);
	function stage(kind, origin) {
		const entries = report.trace.filter(
			(entry) => entry.kind === kind && entry.document === accepted.document,
		);
		check(
			entries.length === 1 && entries[0].origin === origin,
			`Missing, duplicate or forged barrier stage ${kind}`,
		);
		sameBinding([accepted, entries[0]]);
		return entries[0];
	}
	if (report.variant === 'l06-front') {
		before(stage('provider-complete', 'application-report'), held);
		before(released, stage('native-sentinel-started', 'native-observation'));
	} else if (report.variant === 'l06-native') {
		const joined = unique(
			'native-sentinel-joined',
			'native-observation',
			'owned asynchronous sentinel task joined; completion delivery may still be held',
		);
		before(stage('native-sentinel-started', 'native-observation'), joined);
		before(joined, held);
		before(released, stage('native-sentinel-complete', 'native-observation'));
		before(released, stage('destroy-requested', 'native-observation'));
	} else {
		before(stage('destroyed', 'native-hook'), held);
		const delivered = unique(
			'destroyed-delivered',
			'native-observation',
			'exact native Destroyed observation delivered to shared model',
		);
		before(released, delivered);
		before(delivered, permit);
	}
}

export function parseLifecycleOutput(output) {
	check(
		typeof output === 'string' && Buffer.byteLength(output) <= LIMITS.output,
		'Process output capacity exceeded',
	);
	const lines = output.split(/\r?\n/);
	const results = lines.filter((line) => line.startsWith(RESULT_PREFIX));
	check(results.length === 1, 'Missing or duplicate lifecycle result');
	const raw = results[0].slice(RESULT_PREFIX.length);
	parseStrictJson(raw);
	return raw;
}
export function encodeLifecycleAggregate(value) {
	const encoded = JSON.stringify(value, null, 2) + '\n';
	check(Buffer.byteLength(encoded) <= LIMITS.report, 'Aggregate capacity exceeded');
	return encoded;
}
