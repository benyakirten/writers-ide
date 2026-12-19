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

export function validateLifecycleReport(
	raw,
	{ variant, runId, expectedHashes, supervisor, platform },
) {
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
		if (!replacementCase(report.variant) && !platformCase(report.variant)) {
			validateProof(assertion, report.trace, report.variant);
		}
	}
	if (!platformCase(report.variant)) {
		check(
			!report.trace.some((entry) => Object.hasOwn(PLATFORM_DETAILS, entry.kind)),
			'Platform evidence in unrelated case',
		);
	}
	if (replacementCase(report.variant)) {
		validateReplacementSemantics(report, graceful);
	} else {
		check(
			!report.trace.some(
				(entry) =>
					(REPLACEMENT_KINDS.has(entry.kind) &&
						!(platformCase(report.variant) && entry.kind === 'workspace-close-bound')) ||
					entry.kind.startsWith('replacement-'),
			),
			'Replacement evidence in original variant',
		);
		if (platformCase(report.variant)) {
			validatePlatformSemantics(report, platform);
		}
		validateLifecycleSemantics(report, graceful);
	}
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
	if (report.variant !== 'l10-fixture-quit') {
		check(
			veto && BigInt(veto.sequence) < BigInt(visibleDecision.sequence),
			'Native veto did not precede visible decision',
		);
	}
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

const platformCase = (id) => id === 'l10-last-window' || id === 'l10-fixture-quit';
export const PLATFORM_DETAILS = Object.freeze({
	'fixture-quit-scripted': 'fixed native Quit through shared dispatcher; no menu callback claimed',
	'fixture-quit-dispatched': 'shared native Quit dispatcher accepted fixed fixture source',
	'platform-idle-entered': 'shared model entered Idle after final workspace cleanup',
	'platform-idle-observation-start':
		'native UI acknowledgement: no live windows; released owner remains Idle',
	'platform-idle-observation-complete':
		'native UI acknowledgement: no live windows; Idle retained for at least 5000 ms',
	'platform-exit-permit-issued': 'exact graceful model exit permit retained for finalization',
	'platform-exit-permit-consumed':
		'exact graceful model exit permit consumed once after all native destruction',
});
const PLATFORM_TERMINAL =
	'fixture requests code 0 only after exact graceful model permit consumption';
function validatePlatformSemantics(report, platform) {
	check(['darwin', 'win32', 'linux'].includes(platform), 'Unknown platform for L10 proof');
	const trace = report.trace;
	const required =
		report.variant === 'l10-last-window'
			? ['last-workspace-cleanup-complete', 'platform-idle-or-exit', 'exact-one-shot-exit-permit']
			: ['fixture-native-quit-intent', 'explicit-quit-exits', 'exact-one-shot-exit-permit'];
	check(
		required.every((name) => report.assertions.some((assertion) => assertion.name === name)),
		'Unapproved platform assertion contract',
	);
	const idle = report.variant === 'l10-last-window' && platform === 'darwin';
	const scripted = idle || report.variant === 'l10-fixture-quit';
	const records = (kind) => trace.filter((entry) => entry.kind === kind);
	function one(kind, origin) {
		const entries = records(kind);
		check(
			entries.length === 1 && (!origin || entries[0].origin === origin),
			`Missing, duplicate or wrong-source ${kind}`,
		);
		return entries[0];
	}
	function before(left, right) {
		check(BigInt(left.sequence) < BigInt(right.sequence), 'Platform evidence reordered');
	}
	const accepted = one('accepted-fenced-generation', 'application-report');
	check(
		accepted.generation === '1' && accepted.attempt !== null,
		'L10 requires generation-one acceptance',
	);
	const bound = one('workspace-close-bound', 'native-observation');
	sameBinding([accepted, bound]);
	const binding = parseStrictJson(bound.detail);
	const keys = ['service', 'document', 'request', 'attempt', 'fence', 'generation'];
	fields(binding, keys);
	const canonical = Object.fromEntries(keys.map((key) => [key, binding[key]]));
	const identities = keys.slice(0, 5).map((key) => binding[key]);
	const distinct = new Set(identities);
	check(
		bound.detail === JSON.stringify(canonical) &&
			distinct.size === 5 &&
			identities.every((value) => typeof value === 'string' && hex32.test(value)),
		'Noncanonical close binding',
	);
	check(
		binding.document === accepted.document &&
			binding.attempt === accepted.attempt &&
			binding.generation === '1',
		'Foreign canonical close tuple',
	);
	const ready = one('workspace-ready', 'application-report');
	const hash = one('generated-text-hash', 'application-report');
	check(
		hex64.test(hash.detail) && hash.attempt === null && ready.attempt === null,
		'Invalid initial generation or readiness',
	);
	const decision = one('visible-decision', 'native-observation');
	sameBinding([accepted, decision]);
	before(hash, ready);
	before(ready, bound);
	before(bound, decision);
	before(decision, accepted);
	const allowed = new Set([
		'creation-reserved',
		'creation-returned',
		'visible',
		'generated-text-hash',
		'workspace-ready',
		'workspace-close-bound',
		'visible-decision',
		'accepted-fenced-generation',
		'hidden',
		'consumer-complete',
		'provider-complete',
		'native-sentinel-started',
		'native-sentinel-joined',
		'native-sentinel-complete',
		'destroy-requested',
		'destroy-request-returned',
		'destroyed',
		'destroyed-delivered',
		'focus-changed',
		'exit-source-gate-retained',
		'status-requested',
		'status-ready',
		'status-destroy-requested',
		'status-destroy-request-returned',
		'test-termination-permit',
		...Object.keys(PLATFORM_DETAILS),
	]);
	if (report.variant === 'l10-last-window') {
		allowed.add('programmatic-close-request');
		allowed.add('close-veto');
		const request = one('programmatic-close-request', 'application-report');
		const veto = one('close-veto', 'native-hook');
		before(ready, request);
		before(request, veto);
		before(veto, bound);
	}
	for (const [kind, detail] of Object.entries(PLATFORM_DETAILS)) {
		const expected = kind.startsWith('platform-idle-')
			? Number(idle)
			: kind.startsWith('fixture-quit-')
				? Number(scripted)
				: 1;
		const entries = records(kind);
		check(entries.length === expected, `Wrong platform cardinality for ${kind}`);
		for (const entry of entries) {
			check(entry.document === accepted.document, `Foreign workspace document for ${kind}`);
			check(
				entry.detail === detail &&
					entry.origin ===
						(kind === 'fixture-quit-scripted' ? 'fixture-failpoint' : 'native-observation'),
				`Wrong closed platform detail for ${kind}`,
			);
		}
	}
	const issued = one('platform-exit-permit-issued');
	const consumed = one('platform-exit-permit-consumed');
	const delivered = one('destroyed-delivered');
	const returned = one('destroy-request-returned');
	const destroyed = trace.filter(
		(entry) => entry.kind === 'destroyed' && entry.document === accepted.document,
	);
	check(destroyed.length === 1, 'Missing actual workspace destruction');
	before(returned, delivered);
	before(destroyed[0], delivered);
	before(delivered, issued);
	before(issued, consumed);
	const hidden = one('hidden');
	const consumer = one('consumer-complete');
	const provider = one('provider-complete');
	const started = one('native-sentinel-started');
	const joined = one('native-sentinel-joined');
	const complete = one('native-sentinel-complete');
	before(hidden, consumer);
	before(consumer, provider);
	before(started, joined);
	before(joined, complete);
	const reservations = records('creation-reserved');
	const workspace = reservations.filter((entry) => entry.detail === 'workspace');
	const statuses = reservations.filter((entry) => entry.detail === 'status');
	check(
		workspace.length === 1 &&
			statuses.length <= 1 &&
			reservations.length === workspace.length + statuses.length,
		'Extra workspace or reservation',
	);
	const status = statuses[0];
	if (status) {
		const statusReady = one('status-ready', 'application-report');
		const statusRequest = one('status-destroy-requested', 'native-observation');
		const statusReturn = one('status-destroy-request-returned', 'native-observation');
		const actual = records('destroyed').filter((entry) => entry.document === status.document);
		check(
			actual.length === 1 && actual[0].origin === 'native-hook',
			'Missing actual status destruction',
		);
		sameBinding([status, statusReady, statusRequest, statusReturn, actual[0]]);
		before(statusReady, statusRequest);
		before(delivered, statusRequest);
		before(statusReturn, consumed);
		before(actual[0], consumed);
		if (idle) {
			before(statusReturn, one('platform-idle-observation-start'));
			before(actual[0], one('platform-idle-observation-start'));
		}
	} else {
		check(!trace.some((entry) => entry.kind.startsWith('status-')), 'Unreserved status evidence');
	}
	if (idle) {
		const entered = one('platform-idle-entered');
		const start = one('platform-idle-observation-start');
		const end = one('platform-idle-observation-complete');
		before(delivered, entered);
		before(entered, start);
		before(start, end);
		before(end, one('fixture-quit-scripted'));
		check(
			BigInt(end.elapsedMs) - BigInt(start.elapsedMs) >= 5000n,
			'Idle shorter than five acknowledged native seconds',
		);
	}
	if (scripted) {
		const script = one('fixture-quit-scripted');
		const dispatch = one('fixture-quit-dispatched');
		before(script, dispatch);
		if (idle) {
			before(dispatch, issued);
		} else {
			before(ready, script);
			before(dispatch, bound);
		}
	}
	const terminal = one('test-termination-permit', 'fixture-failpoint');
	check(terminal.detail === PLATFORM_TERMINAL, 'Wrong model-authorized terminal boundary');
	before(consumed, terminal);
	const evidence = trace.slice(0, -1).map((entry) => entry.sequence);
	for (const assertion of report.assertions) {
		fields(assertion, ['name', 'passed', 'evidence']);
		check(
			assertion.passed === true && JSON.stringify(assertion.evidence) === JSON.stringify(evidence),
			'Platform assertion does not reference complete direct proof',
		);
	}
	for (const entry of trace) {
		check(allowed.has(entry.kind), `Unexpected platform record ${entry.kind}`);
		if (entry.kind === 'exit-source-gate-retained') {
			check(
				entry.origin === 'native-observation' &&
					entry.detail === 'source unclassified; code=None is not explicit Quit',
				'Invalid unclassified exit observation',
			);
			sameBinding([accepted, entry]);
			before(accepted, entry);
		}
		if (entry.document === accepted.document) {
			const initial = BigInt(entry.sequence) < BigInt(hash.sequence);
			const beforeBinding = BigInt(entry.sequence) < BigInt(bound.sequence);
			check(
				entry.attempt === (beforeBinding ? null : accepted.attempt) &&
					(entry.generation === '1' || (initial && entry.generation === '0')),
				'Changed platform workspace tuple',
			);
		} else {
			check(
				status &&
					entry.document === status.document &&
					entry.attempt === accepted.attempt &&
					entry.generation === '1',
				'Extra or foreign lifetime',
			);
		}
		if (entry.kind === 'focus-changed') {
			check(
				entry.origin === 'native-hook' && ['focused', 'unfocused'].includes(entry.detail),
				'Forged focus callback',
			);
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

export const REPLACEMENT_IDS = Object.freeze([
	'l06-old-incarnation-replay',
	'l07-completion-loss',
	'l07-destroy-during-create',
	'l08-reopen-frontend',
	'l08-reopen-native',
	'l09-before-create',
]);
export const QUIT_RACE_IDS = Object.freeze([
	'l09-during-create',
	'l09-before-admit',
	'l09-before-show',
	'l09-show-success',
	'l09-show-uncertain',
]);
const quitRace = (id) => QUIT_RACE_IDS.includes(id);
const replacementCase = (id) => REPLACEMENT_IDS.includes(id) || quitRace(id);
export const QUIT_GATES = Object.freeze({
	'l09-during-create': 'quit-during-create',
	'l09-before-admit': 'quit-before-admit',
	'l09-before-show': 'quit-before-show',
	'l09-show-success': 'quit-show-result',
	'l09-show-uncertain': 'quit-show-result',
});
export const EMPTY_HASH = 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855';
export const EMPTY_SENTINEL = 'empty-replacement-document';
export const EXTRA_SHOW_REOPEN_DETAIL =
	'fixed Reopen after withheld Show; no new candidate allowed';
export const QUIT_DETAILS = Object.freeze({
	'replacement-show-ready': 'admission complete; native Show not dispatched',
	'replacement-show-dispatch-started': 'native-only begin_show succeeded; Show may expose document',
	'replacement-show-dispatch-refused': 'pending Show refused after native Quit; no Show dispatched',
	'show-completion-held': 'actual native Show observed; model completion held',
	'show-completion-withheld': 'actual Show completion not delivered; model outcome unresolved',
	'quit-race-retained': 'Quit retained unresolved Show; no starts, disposal or new replacement',
	'replacement-abort-requested': 'shared model requested destruction of never-shown candidate',
	'replacement-abort-delivered':
		'exact native candidate destruction delivered; reservation released',
	'replacement-consent-issued': 'fresh visible decision issued without initialization permission',
	'replacement-consent-cancelled': 'consent-only decision cancelled; visible bootstrap retained',
	'shown-quit-close-requested': 'shared model requested a fresh close for shown replacement',
	'quit-race-reopen-refused': 'Reopen refused while Quit retains unresolved Show',
});
export const REPLACEMENT_DETAILS = Object.freeze({
	...QUIT_DETAILS,
	'replacement-build-returned-hidden': 'native build returned; replacement visibility false',
	'replacement-created-delivered': 'actual creation success delivered to shared model',
	'replacement-ready-observed': 'inert replacement page reports attached sink ready',
	'replacement-admitted': 'shared model admitted exact hidden replacement; no starts granted',
	'replacement-show-requested': 'native Show requested after exact admission',
	'replacement-visible': 'native replacement visibility true after Show',
	'replacement-shown-delivered': 'actual Show success delivered; replacement is current',
	'replacement-start-granted':
		'one initialization grant after Show and predecessor status destruction',
	'status-readonly': 'predecessor released; status controls revoked without retargeting',
	'fixture-reopen-injected': 'fixed native Reopen stimulus; not an OS route',
	'reopen-coalesced': 'one retained Reopen; held barrier still blocks replacement',
	'fixture-quit-injected': 'fixed native Quit before replacement registration; not an OS route',
	'model-exit-permit-issued': 'shared model issued graceful exit permit after fixture Quit',
	'model-exit-permit-consumed':
		'exact shared-model exit permit consumed once after status retirement',
	'creation-delivery-withheld': 'actual hidden build retained; Created completion not delivered',
	'replacement-ownership-retained':
		'uncertain or incomplete creation retained; no admission, Show or starts',
	'old-destruction-rejected': 'retired owner refused; current visible workspace unchanged',
});
export const REPLACEMENT_BASE_DETAILS = Object.freeze({
	destroyed: 'exact pre-registered native label',
	'destroy-requested': 'request only; completion is not destruction',
	'status-requested': 'shared model effect; native scheduler or failure transition',
	'status-ready': 'independent document ready',
	'status-destroy-requested': 'workspace released; await separate status Destroyed callback',
	'status-destroy-request-returned': 'request result only; not actual status destruction',
});
export const EXTRA_REOPEN_DETAIL = 'fixed Reopen after withheld creation; no new candidate allowed';
export const REPLACEMENT_PROOF_KINDS = Object.freeze({
	'replay-labelled-as-injection': ['old-destruction-replayed'],
	'old-destroy-cannot-release-current-owner': ['old-destruction-rejected'],
	'registered-before-create': ['workspace-registered', 'replacement-build-returned-hidden'],
	'real-hidden-window-built': ['replacement-build-returned-hidden'],
	'creation-delivery-suppressed': ['creation-delivery-withheld'],
	'uncertain-ownership-retained': ['replacement-ownership-retained'],
	'no-replacement-or-admission': ['replacement-ownership-retained'],
	'exact-destruction-during-create-retained': ['destroyed', 'replacement-ownership-retained'],
	'native-reopen-during-frontend-barrier': [
		'replacement-gate-held',
		'fixture-reopen-injected',
		'replacement-gate-released',
	],
	'native-reopen-during-native-barrier': [
		'replacement-gate-held',
		'fixture-reopen-injected',
		'replacement-gate-released',
	],
	'one-pending-reopen': ['reopen-coalesced'],
	'immediate-status': ['fixture-reopen-injected', 'status-requested', 'status-ready'],
	'no-overlapping-workspace': ['destroyed', 'workspace-registered'],
	'replacement-after-all-barriers': [
		'provider-complete',
		'native-sentinel-complete',
		'destroyed',
		'replacement-start-granted',
	],
	'explicit-before-create-barrier': ['replacement-gate-held', 'fixture-quit-injected'],
	'native-quit-wins': [
		'fixture-quit-injected',
		'model-exit-permit-issued',
		'model-exit-permit-consumed',
	],
	'no-managed-start': ['model-exit-permit-consumed'],
	'explicit-during-create-barrier': ['replacement-gate-held', 'fixture-quit-injected'],
	'created-owner-retained-until-destroyed': [
		'replacement-abort-requested',
		'destroyed',
		'replacement-abort-delivered',
	],
	'explicit-before-admit-barrier': ['replacement-gate-held', 'fixture-quit-injected'],
	'explicit-before-show-barrier': ['replacement-show-ready', 'fixture-quit-injected'],
	'unshown-replacement-not-started': [
		'replacement-show-dispatch-refused',
		'replacement-abort-delivered',
	],
	'quit-during-show-barrier': [
		'show-completion-held',
		'fixture-quit-injected',
		'quit-race-retained',
	],
	'actual-show-observed': ['replacement-show-dispatch-started', 'replacement-visible'],
	'fresh-visible-loss-decision': [
		'shown-quit-close-requested',
		'workspace-close-bound',
		'replacement-consent-issued',
		'replacement-consent-observed',
		'accepted-fenced-generation',
	],
	'predecessor-consent-not-reused': ['workspace-close-bound', 'replacement-consent-observed'],
	'uncertain-show-retains-owner': ['show-completion-withheld', 'quit-race-retained'],
	'no-second-replacement': ['quit-race-reopen-refused'],
});
const REPLACEMENT_KINDS = new Set([
	...Object.keys(REPLACEMENT_DETAILS),
	'workspace-registered',
	'workspace-close-bound',
	'replacement-gate-held',
	'replacement-gate-released',
	'old-destruction-replayed',
	'replacement-consent-observed',
]);

function validateQuitCardinalities(report) {
	const race = quitRace(report.variant);
	const show = report.variant.startsWith('l09-show-');
	const success = report.variant === 'l09-show-success';
	const uncertain = report.variant === 'l09-show-uncertain';
	const rules = {
		'replacement-show-ready': show || report.variant === 'l09-before-show',
		'replacement-show-dispatch-started': show,
		'show-completion-held': show,
		'replacement-show-dispatch-refused': report.variant === 'l09-before-show',
		'replacement-abort-requested': !show,
		'replacement-abort-delivered': !show,
		'quit-race-retained': show,
		'shown-quit-close-requested': success,
		'replacement-consent-issued': success,
		'replacement-consent-observed': success,
		'replacement-consent-cancelled': false,
		'show-completion-withheld': uncertain,
		'quit-race-reopen-refused': uncertain,
	};
	for (const [kind, expected] of Object.entries(rules)) {
		const entries = report.trace.filter((entry) => entry.kind === kind);
		check(entries.length === Number(race && expected), `Wrong Quit cardinality: ${kind}`);
	}
}

function validateReplacementSemantics(report, graceful) {
	const trace = report.trace;
	const before = (left, right) =>
		check(
			left && right && BigInt(left.sequence) < BigInt(right.sequence),
			'Replacement evidence reordered',
		);
	function records(kind, document) {
		return trace.filter(
			(entry) => entry.kind === kind && (document === undefined || entry.document === document),
		);
	}
	function one(kind, origin, document) {
		const entries = records(kind, document);
		check(entries.length === 1, `Missing or duplicate replacement ${kind}`);
		check(entries[0].origin === origin, `Wrong replacement ${kind} origin`);
		return entries[0];
	}
	function absent(kinds, document) {
		for (const kind of kinds) {
			check(records(kind, document).length === 0, `Unexpected replacement ${kind}`);
		}
	}
	function canonical(entry, keys) {
		const value = parseStrictJson(entry.detail);
		fields(value, keys);
		const ordered = Object.fromEntries(keys.map((key) => [key, value[key]]));
		check(entry.detail === JSON.stringify(ordered), 'Noncanonical structured replacement detail');
		return value;
	}
	function binding(entry) {
		const value = canonical(entry, [
			'service',
			'document',
			'request',
			'attempt',
			'fence',
			'generation',
		]);
		for (const key of ['service', 'document', 'request', 'attempt', 'fence']) {
			check(typeof value[key] === 'string' && hex32.test(value[key]), 'Invalid close identity');
		}
		const identities = ['service', 'document', 'request', 'attempt', 'fence'].map(
			(key) => value[key],
		);
		const uniqueIdentities = new Set(identities);
		check(uniqueIdentities.size === identities.length, 'Close identities reused across roles');
		counter(value.generation);
		check(BigInt(value.generation) <= 9223372036854775807n, 'Replacement counter exceeds i64');
		check(
			value.document === entry.document &&
				value.attempt === entry.attempt &&
				value.generation === entry.generation,
			'Close detail disagrees with trace tuple',
		);
		return value;
	}
	const race = quitRace(report.variant);
	const showSuccess = report.variant === 'l09-show-success';
	const uncertain = report.variant === 'l09-show-uncertain';
	const abort = race && !report.variant.startsWith('l09-show-');
	const quit = report.variant === 'l09-before-create';
	const negative = report.variant.startsWith('l07-') || uncertain;
	const replay = report.variant === 'l06-old-incarnation-replay';
	const nativeGate = report.variant === 'l08-reopen-native';
	const registrations = records('workspace-registered');
	check(registrations.length === (quit ? 1 : 2), 'Wrong workspace lifetime count');
	const workspaces = registrations.map((entry) => entry.document);
	const uniqueWorkspaces = new Set(workspaces);
	check(uniqueWorkspaces.size === workspaces.length, 'Workspace document reused');
	const predecessor = workspaces[0];
	const child = workspaces[1];
	const services = [];
	const closeBindings = [];
	for (const [index, registration] of registrations.entries()) {
		check(
			registration.origin === 'native-observation' &&
				registration.generation === '0' &&
				registration.attempt === null,
			'Invalid workspace registration tuple',
		);
		const detail = canonical(registration, ['service', 'predecessor']);
		check(
			typeof detail.service === 'string' &&
				hex32.test(detail.service) &&
				!services.includes(detail.service),
			'Invalid or reused workspace service',
		);
		services.push(detail.service);
		if (index === 0) {
			check(detail.predecessor === null, 'Initial workspace has predecessor');
		} else {
			check(
				JSON.stringify(detail.predecessor) === JSON.stringify(closeBindings[0]),
				'Wrong replacement lineage',
			);
			const predecessorIds = ['service', 'document', 'request', 'attempt', 'fence'].map(
				(key) => closeBindings[0][key],
			);
			check(
				!predecessorIds.includes(detail.service) && !predecessorIds.includes(registration.document),
				'Replacement identity reused from predecessor',
			);
		}
		const closed = index === 0 || (!negative && !abort);
		if (closed) {
			const close = one('workspace-close-bound', 'native-observation', registration.document);
			const value = binding(close);
			check(
				value.service === detail.service &&
					value.generation === (index > 0 && showSuccess ? '0' : '1'),
				'Close belongs to wrong service or generation',
			);
			if (index > 0) {
				const predecessorIds = ['service', 'document', 'request', 'attempt', 'fence'].map(
					(key) => closeBindings[0][key],
				);
				for (const key of ['service', 'document', 'request', 'attempt', 'fence']) {
					check(!predecessorIds.includes(value[key]), 'Reused predecessor close identity');
				}
			}
			closeBindings.push(value);
		}
	}
	check(
		records('workspace-close-bound').length === closeBindings.length,
		'Unregistered close binding',
	);
	const statusReservations = records('creation-reserved').filter(
		(entry) => entry.detail === 'status',
	);
	check(
		statusReservations.length >= 1 && statusReservations.length <= 2,
		'Wrong status lifetime count',
	);
	const statuses = statusReservations.map((entry) => entry.document);
	const documents = [...workspaces, ...statuses];
	const uniqueDocuments = new Set(documents);
	check(uniqueDocuments.size === documents.length, 'Native document or label reused');
	for (const entry of trace) {
		check(documents.includes(entry.document), 'Unregistered replacement evidence document');
		for (const key of ['sequence', 'elapsedMs', 'generation']) {
			check(BigInt(entry[key]) <= 9223372036854775807n, 'Replacement counter exceeds i64');
		}
		if (REPLACEMENT_BASE_DETAILS[entry.kind]) {
			check(
				entry.detail === REPLACEMENT_BASE_DETAILS[entry.kind],
				'Wrong native lifetime evidence detail',
			);
		}
		if (entry.kind.startsWith('replacement-')) {
			check(REPLACEMENT_KINDS.has(entry.kind), 'Unknown replacement record');
		}
		if (REPLACEMENT_DETAILS[entry.kind]) {
			const extra =
				(entry.kind === 'fixture-reopen-injected' &&
					((report.variant === 'l07-completion-loss' && entry.detail === EXTRA_REOPEN_DETAIL) ||
						(uncertain && entry.detail === EXTRA_SHOW_REOPEN_DETAIL))) ||
				(race &&
					entry.kind === 'fixture-quit-injected' &&
					entry.detail === `fixed native Quit at ${QUIT_GATES[report.variant]}; not an OS route`);
			check(
				extra || entry.detail === REPLACEMENT_DETAILS[entry.kind],
				'Wrong fixed replacement detail',
			);
			const origin = [
				'fixture-reopen-injected',
				'fixture-quit-injected',
				'creation-delivery-withheld',
				'show-completion-held',
				'show-completion-withheld',
			].includes(entry.kind)
				? 'fixture-failpoint'
				: ['replacement-ready-observed', 'replacement-consent-cancelled'].includes(entry.kind)
					? 'application-report'
					: 'native-observation';
			check(entry.origin === origin, 'Wrong fixed replacement origin');
		}
	}
	const childKinds = Object.keys(REPLACEMENT_DETAILS).filter(
		(kind) =>
			(kind.startsWith('replacement-') &&
				kind !== 'replacement-consent-issued' &&
				kind !== 'replacement-consent-cancelled') ||
			kind === 'creation-delivery-withheld' ||
			kind === 'old-destruction-rejected',
	);
	for (const kind of childKinds) {
		const entries = records(kind);
		check(
			entries.length <= 1 &&
				entries.every(
					(entry) => entry.document === child && entry.generation === '0' && entry.attempt === null,
				),
			'Foreign, stale or duplicate replacement phase',
		);
	}
	check(records('status-readonly').length === 1, 'Duplicate read-only transition');
	const workspaceKinds = [
		'workspace-ready',
		'generated-text-hash',
		'workspace-close-bound',
		'close-veto',
		'visible-decision',
		'accepted-fenced-generation',
		'hidden',
		'consumer-complete',
		'provider-complete',
		'native-sentinel-started',
		'native-sentinel-joined',
		'native-sentinel-complete',
		'destroy-requested',
		'destroy-request-returned',
		'destroyed-delivered',
		'status-requested',
	];
	const statusKinds = [
		'status-ready',
		'status-destroy-requested',
		'status-destroy-request-returned',
		'status-readonly',
	];
	for (const entry of trace) {
		if (workspaceKinds.includes(entry.kind)) {
			check(workspaces.includes(entry.document), 'Workspace proof attributed to status');
		}
		if (statusKinds.includes(entry.kind)) {
			check(statuses.includes(entry.document), 'Status proof attributed to workspace');
		}
	}
	// Count reserved windows, not just visible windows. Destruction releases only its exact label.
	const live = new Set();
	for (const entry of trace) {
		if (entry.kind === 'creation-reserved') {
			check(
				entry.origin === 'native-observation' && !live.has(entry.document),
				'Duplicate native reservation',
			);
			live.add(entry.document);
			const liveWorkspaces = workspaces.filter((document) => live.has(document));
			const liveStatuses = statuses.filter((document) => live.has(document));
			check(
				live.size <= 2 && liveWorkspaces.length <= 1 && liveStatuses.length <= 1,
				'Overlapping native lifetimes',
			);
		}
		if (entry.kind === 'destroyed') {
			check(
				entry.origin === 'native-hook' && live.has(entry.document),
				'Foreign or duplicate native destruction',
			);
			live.delete(entry.document);
		}
	}
	const closedWorkspaces = negative || quit || abort ? [predecessor] : workspaces;
	const chains = new Map();
	for (const document of closedWorkspaces) {
		const registration = registrations[workspaces.indexOf(document)];
		const close = one('workspace-close-bound', 'native-observation', document);
		const reserved = one('creation-reserved', 'native-observation', document);
		check(reserved.detail === 'workspace', 'Wrong workspace reservation role');
		before(registration, reserved);
		const consent = showSuccess && document === child;
		if (consent) {
			absent(['generated-text-hash', 'workspace-ready', 'close-veto'], document);
		}
		const changed = consent ? null : one('generated-text-hash', 'application-report', document);
		if (!consent) {
			check(
				changed.generation === '1' && changed.attempt === null && hex64.test(changed.detail),
				'Missing fresh generation-one Changed',
			);
			const ready = one('workspace-ready', 'application-report', document);
			sameBinding([changed, ready]);
			before(changed, ready);
			const veto = one('close-veto', 'native-hook', document);
			sameBinding([ready, veto]);
			before(ready, veto);
			before(veto, close);
		}
		const ready = consent ? null : one('workspace-ready', 'application-report', document);
		const decision = one('visible-decision', 'native-observation', document);
		const accepted = one('accepted-fenced-generation', 'application-report', document);
		if (consent) {
			const issued = one('replacement-consent-issued', 'native-observation', child);
			const observed = one('replacement-consent-observed', 'application-report', child);
			sameBinding([close, issued, observed]);
			check(
				observed.detail === JSON.stringify({ hash: EMPTY_HASH, sentinel: EMPTY_SENTINEL }),
				'Missing canonical empty consent',
			);
			before(decision, issued);
			before(issued, observed);
			before(observed, accepted);
		}
		before(close, decision);
		before(decision, accepted);
		sameBinding([close, decision, accepted]);
		const kinds = [
			['hidden', 'native-observation'],
			['consumer-complete', 'application-report'],
			['provider-complete', 'application-report'],
			['native-sentinel-started', 'native-observation'],
			['native-sentinel-joined', 'native-observation'],
			['native-sentinel-complete', 'native-observation'],
			['destroy-requested', 'native-observation'],
		];
		let previous = accepted;
		for (const [kind, origin] of kinds) {
			const entry = one(kind, origin, document);
			sameBinding([accepted, entry]);
			before(previous, entry);
			previous = entry;
		}
		const hidden = one('hidden', 'native-observation', document);
		check(BigInt(hidden.elapsedMs) - BigInt(accepted.elapsedMs) <= 5000n, 'Late native hide');
		const returned = one('destroy-request-returned', 'native-observation', document);
		const destroyed = one('destroyed', 'native-hook', document);
		const delivered = one('destroyed-delivered', 'native-observation', document);
		sameBinding([accepted, returned, destroyed, delivered]);
		check(
			returned.detail === 'success is request result only',
			'Destroy return is not actual cleanup',
		);
		before(previous, returned);
		before(previous, destroyed);
		before(destroyed, delivered);
		chains.set(document, { ready, accepted, hidden, destroyed, delivered });
	}
	const initial = chains.get(predecessor);
	check(
		BigInt(initial.ready.elapsedMs) <= BigInt(LIMITS.setup) &&
			BigInt(trace.at(-1).elapsedMs) - BigInt(initial.ready.elapsedMs) <= BigInt(LIMITS.armed),
		'Replacement setup or armed deadline exceeded',
	);
	const initialReturned = one('creation-returned', 'native-observation', predecessor);
	const initialVisible = one('visible', 'native-observation', predecessor);
	check(
		initialReturned.detail === 'workspace' && initialVisible.detail === 'workspace',
		'Wrong initial workspace role',
	);
	before(one('creation-reserved', 'native-observation', predecessor), initialReturned);
	before(initialReturned, initialVisible);
	before(initialVisible, one('generated-text-hash', 'application-report', predecessor));
	sameBinding([
		registrations[0],
		one('creation-reserved', 'native-observation', predecessor),
		initialReturned,
		initialVisible,
	]);
	const requests = records('status-requested');
	check(requests.length === statuses.length, 'Unbound or duplicate status request');
	for (const [index, reservation] of statusReservations.entries()) {
		const owner = index === 0 ? predecessor : child;
		check(chains.has(owner), 'Status bound to unclosed workspace');
		const accepted = chains.get(owner).accepted;
		const request = one('status-requested', 'native-observation', owner);
		sameBinding([accepted, request]);
		before(accepted, request);
		if (index > 0) {
			check(
				BigInt(request.elapsedMs) - BigInt(accepted.elapsedMs) >= 5000n,
				'Child status requested before threshold without failure or Reopen',
			);
		}
		const document = reservation.document;
		const returned = one('creation-returned', 'native-observation', document);
		const visible = one('visible', 'native-observation', document);
		const ready = one('status-ready', 'application-report', document);
		for (const entry of records('status-ready', document).concat(
			records('creation-reserved', document),
			records('creation-returned', document),
			records('visible', document),
		)) {
			sameBinding([accepted, entry], { document: false });
		}
		check(returned.detail === 'status' && visible.detail === 'status', 'Wrong status role');
		before(request, reservation);
		before(reservation, returned);
		before(returned, visible);
		before(visible, ready);
		check(BigInt(visible.elapsedMs) - BigInt(request.elapsedMs) <= 5000n, 'Late status visibility');
		if (graceful) {
			const destroy = one('status-destroy-requested', 'native-observation', document);
			const result = one('status-destroy-request-returned', 'native-observation', document);
			const destroyed = one('destroyed', 'native-hook', document);
			sameBinding([reservation, destroy, result, destroyed]);
			before(ready, destroy);
			before(destroy, result);
			before(destroy, destroyed);
		} else {
			absent(
				['status-destroy-requested', 'status-destroy-request-returned', 'destroyed'],
				document,
			);
		}
	}
	const status = statuses[0];
	const readonly = one('status-readonly', 'native-observation', status);
	sameBinding([initial.accepted, readonly], { document: false });
	before(initial.delivered, readonly);
	for (const kind of ['keep-waiting', 'keep-waiting-observed']) {
		for (const entry of records(kind)) {
			check(
				entry.document === status && entry.origin === 'application-report',
				'Foreign status control report',
			);
			sameBinding([initial.accepted, entry], { document: false });
			before(one('status-ready', 'application-report', status), entry);
			before(entry, readonly);
		}
	}
	const held = records('replacement-gate-held');
	const released = records('replacement-gate-released');
	check(
		held.length === (quit || negative || race ? 2 : 1) &&
			released.length === (negative && !race ? 1 : held.length),
		'Wrong replacement gate count',
	);
	const gateName = nativeGate ? 'predecessor-native' : 'predecessor-frontend';
	function gate(entry, name, reference) {
		check(
			entry.origin === 'fixture-failpoint' && entry.detail === name,
			'Wrong native replacement gate',
		);
		sameBinding([reference, entry]);
	}
	gate(held[0], gateName, initial.accepted);
	gate(released[0], gateName, initial.accepted);
	const barrier = one(
		nativeGate ? 'native-sentinel-joined' : 'provider-complete',
		nativeGate ? 'native-observation' : 'application-report',
		predecessor,
	);
	before(barrier, held[0]);
	const injections = records('fixture-reopen-injected');
	const initialReopens = injections.filter(
		(entry) => entry.detail === REPLACEMENT_DETAILS['fixture-reopen-injected'],
	);
	check(
		initialReopens.length === 3 &&
			injections.length === (report.variant === 'l07-completion-loss' || uncertain ? 4 : 3),
		'Wrong fixed Reopen count',
	);
	let last = held[0];
	for (const entry of initialReopens) {
		sameBinding([initial.accepted, entry]);
		before(last, entry);
		last = entry;
	}
	const coalesced = one('reopen-coalesced', 'native-observation', predecessor);
	sameBinding([initial.accepted, coalesced]);
	before(last, coalesced);
	before(initialReopens[0], one('status-requested', 'native-observation', predecessor));
	check(
		BigInt(one('status-requested', 'native-observation', predecessor).elapsedMs) -
			BigInt(initialReopens[0].elapsedMs) <=
			BigInt(LIMITS.tick),
		'Reopen status not immediate',
	);
	before(coalesced, one('status-ready', 'application-report', status));
	before(one('status-ready', 'application-report', status), released[0]);
	before(
		released[0],
		one(
			nativeGate ? 'native-sentinel-complete' : 'native-sentinel-started',
			'native-observation',
			predecessor,
		),
	);
	validateQuitCardinalities(report);
	if (race) {
		validateQuitCandidate();
	} else if (quit) {
		gate(held[1], 'before-replacement-registration', initial.accepted);
		gate(released[1], 'before-replacement-registration', initial.accepted);
		before(readonly, held[1]);
		const injected = one('fixture-quit-injected', 'fixture-failpoint', predecessor);
		const issued = one('model-exit-permit-issued', 'native-observation', predecessor);
		const consumed = one('model-exit-permit-consumed', 'native-observation', predecessor);
		sameBinding([initial.accepted, injected, issued, consumed]);
		before(held[1], injected);
		before(injected, issued);
		before(injected, released[1]);
		before(released[1], one('status-destroy-requested', 'native-observation', status));
		before(issued, one('status-destroy-requested', 'native-observation', status));
		before(one('destroyed', 'native-hook', status), consumed);
		absent(Object.keys(REPLACEMENT_DETAILS).filter((kind) => kind.startsWith('replacement-')));
	} else {
		before(readonly, registrations[1]);
		const reserved = one('creation-reserved', 'native-observation', child);
		before(registrations[1], reserved);
		const build = one('replacement-build-returned-hidden', 'native-observation', child);
		before(reserved, build);
		sameBinding([registrations[1], reserved, build]);
		one('creation-returned', 'native-observation', child);
		for (const kind of ['creation-returned', 'visible']) {
			const entries = records(kind, child);
			check(entries.length <= 1, 'Duplicate replacement native creation');
			if (entries.length === 1) {
				const entry = entries[0];
				check(
					entry.origin === 'native-observation' && entry.detail === 'workspace',
					'Wrong replacement native role',
				);
				sameBinding([build, entry]);
				before(reserved, entry);
				if (kind === 'creation-returned') {
					before(entry, build);
				} else {
					before(one('replacement-show-requested', 'native-observation', child), entry);
				}
			}
		}
		const childRecords = trace.filter((entry) => entry.document === child);
		for (const entry of childRecords) {
			if (REPLACEMENT_KINDS.has(entry.kind) && entry.kind !== 'workspace-close-bound') {
				check(
					entry.generation === '0' && entry.attempt === null,
					'Replacement phase has stale tuple',
				);
			}
		}
		if (negative) {
			gate(held[1], 'replacement-creation-delivery', build);
			const withheld = one('creation-delivery-withheld', 'fixture-failpoint', child);
			before(build, held[1]);
			before(held[1], withheld);
			const retained = one('replacement-ownership-retained', 'native-observation', child);
			before(withheld, retained);
			absent(
				[
					'workspace-close-bound',
					'workspace-ready',
					'generated-text-hash',
					'accepted-fenced-generation',
					'visible-decision',
					'hidden',
					'consumer-complete',
					'provider-complete',
					'native-sentinel-started',
					'native-sentinel-joined',
					'native-sentinel-complete',
					'replacement-created-delivered',
					'replacement-admitted',
					'replacement-show-requested',
					'replacement-visible',
					'replacement-shown-delivered',
					'replacement-start-granted',
					'visible',
				],
				child,
			);
			if (report.variant === 'l07-completion-loss') {
				const extra = injections.find((entry) => entry.detail === EXTRA_REOPEN_DETAIL);
				sameBinding([initial.accepted, extra]);
				before(withheld, extra);
				before(extra, retained);
				absent(
					['destroy-requested', 'destroy-request-returned', 'destroyed', 'destroyed-delivered'],
					child,
				);
			} else {
				const request = one('destroy-requested', 'native-observation', child);
				const returned = one('destroy-request-returned', 'native-observation', child);
				const destroyed = one('destroyed', 'native-hook', child);
				absent(['destroyed-delivered'], child);
				sameBinding([build, request, returned, destroyed]);
				check(
					returned.detail === 'success is request result only',
					'Candidate destroy return lacks success',
				);
				before(withheld, request);
				before(request, returned);
				before(request, destroyed);
				before(destroyed, retained);
				before(returned, retained);
			}
		} else {
			const created = one('replacement-created-delivered', 'native-observation', child);
			const ready = one('replacement-ready-observed', 'application-report', child);
			const admitted = one('replacement-admitted', 'native-observation', child);
			const show = one('replacement-show-requested', 'native-observation', child);
			const visible = one('replacement-visible', 'native-observation', child);
			const shown = one('replacement-shown-delivered', 'native-observation', child);
			const start = one('replacement-start-granted', 'native-observation', child);
			before(build, created);
			before(reserved, ready);
			before(created, admitted);
			before(ready, admitted);
			before(admitted, show);
			before(show, visible);
			before(visible, shown);
			before(shown, one('status-destroy-requested', 'native-observation', status));
			before(one('destroyed', 'native-hook', status), start);
			before(start, one('generated-text-hash', 'application-report', child));
			if (replay) {
				const injected = one('old-destruction-replayed', 'fixture-failpoint', predecessor);
				const source = canonical(injected, ['sourceSequence']);
				counter(source.sourceSequence);
				check(
					source.sourceSequence === initial.destroyed.sequence,
					'Replay source is not predecessor actual Destroyed',
				);
				sameBinding([initial.accepted, injected]);
				const rejected = one('old-destruction-rejected', 'native-observation', child);
				before(shown, injected);
				before(injected, rejected);
				before(rejected, start);
			}
		}
	}
	if (!replay) {
		absent(['old-destruction-replayed', 'old-destruction-rejected']);
	}
	if (!quit && !race) {
		absent(['fixture-quit-injected', 'model-exit-permit-issued', 'model-exit-permit-consumed']);
	}
	if (!negative || race) {
		absent(['creation-delivery-withheld', 'replacement-ownership-retained']);
	}
	const terminal = one('test-termination-permit', 'fixture-failpoint');
	check(terminal === trace.at(-1), 'Evidence after terminal marker');
	const finalBinding = !negative && !quit && !abort ? chains.get(child).accepted : initial.accepted;
	sameBinding([finalBinding, terminal]);
	if (race && graceful) {
		before(one('model-exit-permit-consumed', 'native-observation'), terminal);
	}
	if (graceful) {
		check(live.size === 0, 'Graceful result retains native windows');
	}
	function validateQuitCandidate() {
		const id = report.variant;
		const show = id.startsWith('l09-show-');
		const zero = registrations[1];
		const reserved = one('creation-reserved', 'native-observation', child);
		const returned = one('creation-returned', 'native-observation', child);
		const built = one('replacement-build-returned-hidden', 'native-observation', child);
		check(
			reserved.detail === 'workspace' && returned.detail === 'workspace',
			'Wrong candidate role',
		);
		sameBinding([zero, reserved, returned, built]);
		before(readonly, zero);
		before(initial.delivered, zero);
		before(zero, reserved);
		before(reserved, returned);
		before(returned, built);
		absent(
			['replacement-start-granted', 'generated-text-hash', 'workspace-ready', 'close-veto'],
			child,
		);
		const phases = {
			'replacement-created-delivered': true,
			'replacement-ready-observed': id !== 'l09-during-create',
			'replacement-admitted': show || id === 'l09-before-show',
			'replacement-show-requested': show,
			'replacement-visible': show,
			'replacement-shown-delivered': showSuccess,
		};
		for (const [kind, expected] of Object.entries(phases)) {
			const entries = records(kind);
			if (kind === 'replacement-ready-observed' && !expected) {
				check(entries.length <= 1, 'Duplicate inert readiness');
			} else {
				check(entries.length === Number(expected), `Wrong Quit phase ${kind}`);
			}
			for (const entry of entries) {
				sameBinding([zero, entry]);
			}
		}
		for (const kind of Object.keys(QUIT_DETAILS)) {
			if (kind === 'replacement-consent-issued') {
				continue;
			}
			for (const entry of records(kind)) {
				sameBinding([zero, entry]);
			}
		}
		const target = QUIT_GATES[id];
		gate(held[1], target, zero);
		gate(released[1], target, zero);
		const injected = one('fixture-quit-injected', 'fixture-failpoint', child);
		sameBinding([zero, injected]);
		before(built, held[1]);
		before(held[1], injected);
		before(injected, released[1]);
		const created = one('replacement-created-delivered', 'native-observation', child);
		before(built, created);
		if (id === 'l09-during-create') {
			before(released[1], created);
		} else {
			before(created, held[1]);
			before(one('replacement-ready-observed', 'application-report', child), held[1]);
		}
		if (show || id === 'l09-before-show') {
			const admitted = one('replacement-admitted', 'native-observation', child);
			before(created, admitted);
			before(one('replacement-ready-observed', 'application-report', child), admitted);
			before(admitted, one('replacement-show-ready', 'native-observation', child));
			before(one('replacement-show-ready', 'native-observation', child), held[1]);
		}
		if (show) {
			const ordered = [
				'replacement-show-ready',
				'replacement-show-dispatch-started',
				'replacement-show-requested',
				'replacement-visible',
				'show-completion-held',
			];
			let previous = one(ordered[0], 'native-observation', child);
			for (const kind of ordered.slice(1)) {
				const entry = one(
					kind,
					kind === 'show-completion-held' ? 'fixture-failpoint' : 'native-observation',
					child,
				);
				before(previous, entry);
				previous = entry;
			}
			before(previous, held[1]);
			before(released[1], one('quit-race-retained', 'native-observation', child));
			for (const entry of records('visible', child)) {
				check(
					entry.origin === 'native-observation' && entry.detail === 'workspace',
					'Wrong real Show observation',
				);
				sameBinding([zero, entry]);
				before(one('replacement-show-requested', 'native-observation', child), entry);
				before(entry, one('replacement-visible', 'native-observation', child));
			}
			check(records('visible', child).length <= 1, 'Duplicate real Show visibility');
		} else {
			absent(
				[
					'visible',
					'workspace-close-bound',
					'visible-decision',
					'accepted-fenced-generation',
					'hidden',
					'consumer-complete',
					'provider-complete',
					'native-sentinel-started',
					'native-sentinel-joined',
					'native-sentinel-complete',
					'destroyed-delivered',
					'status-requested',
				],
				child,
			);
			if (id === 'l09-before-show') {
				before(released[1], one('replacement-show-dispatch-refused', 'native-observation', child));
				before(
					one('replacement-show-dispatch-refused', 'native-observation', child),
					one('replacement-abort-requested', 'native-observation', child),
				);
			}
			const authorized = one('replacement-abort-requested', 'native-observation', child);
			const request = one('destroy-requested', 'native-observation', child);
			const result = one('destroy-request-returned', 'native-observation', child);
			const actual = one('destroyed', 'native-hook', child);
			const delivered = one('replacement-abort-delivered', 'native-observation', child);
			sameBinding([zero, request, result, actual]);
			check(result.detail === 'success is request result only', 'Abort request failed');
			before(released[1], authorized);
			before(created, authorized);
			before(authorized, request);
			before(request, result);
			before(request, actual);
			before(actual, delivered);
			before(result, delivered);
		}
		if (uncertain) {
			check(
				statuses.length === 1 && live.has(child) && live.has(status) && live.size === 2,
				'Uncertain Show lost ownership',
			);
			absent(
				[
					'workspace-close-bound',
					'visible-decision',
					'accepted-fenced-generation',
					'hidden',
					'consumer-complete',
					'provider-complete',
					'native-sentinel-started',
					'native-sentinel-joined',
					'native-sentinel-complete',
					'destroy-requested',
					'destroy-request-returned',
					'destroyed',
					'destroyed-delivered',
					'status-requested',
				],
				child,
			);
			absent(['model-exit-permit-issued', 'model-exit-permit-consumed']);
			const withheld = one('show-completion-withheld', 'fixture-failpoint', child);
			const extra = injections.find((entry) => entry.detail === EXTRA_SHOW_REOPEN_DETAIL);
			check(extra, 'Missing extra unresolved Show Reopen');
			sameBinding([zero, extra]);
			before(one('quit-race-retained', 'native-observation', child), withheld);
			before(withheld, extra);
			before(extra, one('quit-race-reopen-refused', 'native-observation', child));
		} else {
			const final = showSuccess ? chains.get(child).accepted : initial.accepted;
			if (showSuccess) {
				const shown = one('replacement-shown-delivered', 'native-observation', child);
				const requested = one('shown-quit-close-requested', 'native-observation', child);
				before(one('quit-race-retained', 'native-observation', child), shown);
				before(shown, requested);
				before(requested, one('status-destroy-requested', 'native-observation', status));
				before(
					one('destroyed', 'native-hook', status),
					one('workspace-close-bound', 'native-observation', child),
				);
			} else {
				check(statuses.length === 1, 'Abort created child status');
			}
			const issued = one('model-exit-permit-issued', 'native-observation', final.document);
			const consumed = one('model-exit-permit-consumed', 'native-observation', final.document);
			sameBinding([final, issued, consumed]);
			before(
				showSuccess
					? chains.get(child).delivered
					: one('replacement-abort-delivered', 'native-observation', child),
				issued,
			);
			before(issued, consumed);
			if (!showSuccess) {
				before(issued, one('status-destroy-requested', 'native-observation', status));
			}
			for (const document of statuses) {
				const owner = document === status ? predecessor : child;
				before(
					chains.get(owner).delivered,
					one('status-destroy-requested', 'native-observation', document),
				);
				before(one('destroyed', 'native-hook', document), consumed);
			}
		}
		// A second target gate cannot overlap the predecessor gate.
		before(released[0], held[1]);
	}
	function proofDocument(name, kind) {
		if (race) {
			if (['model-exit-permit-issued', 'model-exit-permit-consumed'].includes(kind)) {
				return showSuccess ? child : predecessor;
			}
			return child;
		}
		if (kind === 'status-ready') {
			return status;
		}
		if (kind === 'workspace-registered') {
			return child;
		}
		if (kind === 'destroyed') {
			return name === 'exact-destruction-during-create-retained' ? child : predecessor;
		}
		if (
			(kind.startsWith('replacement-') && !kind.startsWith('replacement-gate-')) ||
			kind === 'creation-delivery-withheld' ||
			kind === 'old-destruction-rejected'
		) {
			return child;
		}
		return predecessor;
	}
	for (const assertion of report.assertions) {
		fields(assertion, ['name', 'passed', 'evidence']);
		check(
			assertion.passed === true &&
				Array.isArray(assertion.evidence) &&
				assertion.evidence.length > 0,
			'Missing replacement assertion evidence',
		);
		const sequences = new Set(assertion.evidence);
		check(sequences.size === assertion.evidence.length, 'Duplicate replacement proof evidence');
		const required = REPLACEMENT_PROOF_KINDS[assertion.name];
		check(required, 'Unknown replacement proof');
		for (const kind of required) {
			check(
				trace.some(
					(entry) =>
						entry.kind === kind &&
						entry.document === proofDocument(assertion.name, kind) &&
						sequences.has(entry.sequence) &&
						(assertion.name !== 'explicit-before-create-barrier' ||
							kind !== 'replacement-gate-held' ||
							entry.detail === 'before-replacement-registration'),
				),
				'Replacement proof missing direct source evidence',
			);
		}
		let previousProof = 0n;
		for (const sequence of assertion.evidence) {
			counter(sequence);
			check(BigInt(sequence) > previousProof, 'Reordered replacement proof');
			previousProof = BigInt(sequence);
			check(
				trace.some(
					(entry) => entry.sequence === sequence && entry.kind !== 'test-termination-permit',
				),
				'Replacement proof lacks direct evidence',
			);
		}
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
