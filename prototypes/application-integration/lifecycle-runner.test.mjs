import test from 'node:test';
import assert from 'node:assert/strict';
import {
	mkdtemp,
	mkdir,
	readFile,
	writeFile,
	rm,
	lstat,
	symlink,
	realpath,
} from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import {
	CATALOG,
	SMOKE_IDS,
	SLICE_DETAILS,
	GATES,
	LIMITS,
	PROOFS,
	RESULT_PREFIX,
	sha256,
	parseStrictJson,
	parseLifecycleSelector,
	validateCatalog,
	validateLifecycleReport,
	parseLifecycleOutput,
	encodeLifecycleAggregate,
} from './lifecycle-report.mjs';
import {
	runLifecycle,
	OWNER_MARKER,
	FIXTURE_ROOT,
	verifyLifecycleOwnership,
	removeLifecycleScratch,
	readBoundedFile,
	fingerprintSources,
	calculateLifecycleSourceHashes,
	prepareLifecycleArtifacts,
} from './lifecycle-runner.mjs';
import { EnvironmentUnavailable } from './platform.mjs';

const RUN = '1'.repeat(32);
const WORKSPACE = 'a'.repeat(32);
const STATUS = 'c'.repeat(32);
const HASHES = { nativeSourceSha256: '1'.repeat(64), frontendSourceSha256: '2'.repeat(64) };
const SUPERVISOR = {
	expectedCode: 0,
	expectedCodeVerified: true,
	processTreeCleaned: true,
	deadlineExceeded: false,
};
const smoke = SMOKE_IDS.map((id) => CATALOG.variants.find((row) => row.id === id));
const implemented = CATALOG.variants.filter((row) => row.implemented);
const variantFor = (id) => CATALOG.variants.find((row) => row.id === id);

// Synthetic records test the portable verifier only. They are never desktop evidence.
function fixture(id = 'l03-fast', runId = RUN) {
	const variant = variantFor(id);
	const trace = [];
	let attempt = null;
	let generation = '1';
	let elapsed = 0;
	function note(
		origin,
		kind,
		{ document = WORKSPACE, detail = SLICE_DETAILS[kind] ?? 'synthetic portable test', time } = {},
	) {
		elapsed = time ?? elapsed + 1;
		const entry = {
			sequence: String(trace.length + 1),
			elapsedMs: String(elapsed),
			origin,
			kind,
			document,
			attempt,
			generation,
			detail,
		};
		trace.push(entry);
		return entry;
	}
	const app = (kind, options) => note('application-report', kind, options);
	const native = (kind, options) => note('native-observation', kind, options);
	const hook = (kind) => note('native-hook', kind);
	function gate() {
		const detail = {
			'l06-front': 'hold frontend completion delivery',
			'l06-native': 'hold joined native sentinel delivery',
			'l06-destroy': 'hold actual native Destroyed delivery to model',
		}[id];
		note('fixture-failpoint', 'gate-held', { detail });
		native('held-barrier-owner-retained', {
			detail: 'shared model retains exact owner and missing barrier; next stage blocked',
		});
		note('fixture-failpoint', 'gate-released', {
			detail: 'explicit release only after retained-owner observation',
		});
	}
	native('creation-reserved', { detail: 'workspace' });
	native('creation-returned', { detail: 'workspace' });
	native('visible', { detail: 'workspace' });
	app('generated-text-hash', { detail: 'e'.repeat(64) });
	app('workspace-ready');
	hook('close-veto');
	attempt = 'b'.repeat(32);
	native('visible-decision');
	if (id === 'l01-cancel' || id === 'l01-window-control') {
		app('cancel');
		generation = '2';
		app('generated-text-hash', { detail: 'e'.repeat(64) });
		native('cancelled-document-still-visible');
		hook('close-veto');
		attempt = 'd'.repeat(32);
		native('visible-decision');
	} else if (id === 'l01-stale') {
		generation = '2';
		app('generated-text-hash', { detail: 'f'.repeat(64) });
		native('stale-acceptance-rejected');
	}
	app('accepted-fenced-generation', { time: 100 });
	native('hidden');
	if (id === 'l02-lost-reply') {
		const detail = JSON.stringify({
			outcome: 'accepted',
			acceptedGeneration: generation,
			host: 'pending',
			drain: 'not-requested',
			destroyed: false,
		});
		note('fixture-failpoint', 'cleanup-delivery-held');
		note('fixture-failpoint', 'accept-reply-withheld');
		native('close-status-read', { detail });
		native('duplicate-accept-no-effects');
		native('late-cancel-refused');
		native('close-status-read', { detail });
		app('close-recovery-observed');
		note('fixture-failpoint', 'cleanup-delivery-released');
	}
	if (id === 'l04-hidden' || id === 'l04-other-application') {
		native('hidden-ipc-scheduled');
		native('status-requested', { time: 5100 });
		native('creation-reserved', { document: STATUS, detail: 'status' });
		native('creation-returned', { document: STATUS, detail: 'status' });
		native('visible', { document: STATUS, detail: 'status' });
		app('status-ready', { document: STATUS });
		native('hidden-ipc-completion-sent', { time: 60102 });
		app('hidden-timer-observed');
		app('hidden-ipc-observed');
		if (id === 'l04-other-application') {
			native('hidden-probes-ready-sent', { document: STATUS });
			app('operator-switched-application', { document: STATUS });
		}
		native('hidden-check-released');
	}
	if (variant.expectedDisposition === 'expected-incomplete') {
		if (id === 'l05-failure') {
			app('consumer-cleanup-failed', { time: 200 });
		} else if (id === 'l05-stall') {
			app('workspace-stall-started', { time: 200 });
		}
		native('status-requested', { time: id === 'l05-failure' ? 201 : 5100 });
		native('creation-reserved', { document: STATUS, detail: 'status' });
		native('creation-returned', { document: STATUS, detail: 'status' });
		native('visible', { document: STATUS, detail: 'status' });
		app('status-ready', { document: STATUS });
		app('keep-waiting', { document: STATUS });
		app('keep-waiting-observed', { document: STATUS });
		if (id === 'l05-stall') {
			app('workspace-stall-finished', { time: 15200 });
		}
		native('missing-barrier-owner-retained');
	} else {
		app('consumer-complete');
		app('provider-complete');
		if (id === 'l06-front') {
			gate();
		}
		native('native-sentinel-started');
		native('native-sentinel-joined', {
			detail: 'owned asynchronous sentinel task joined; completion delivery may still be held',
		});
		if (id === 'l06-native') {
			gate();
		}
		native('native-sentinel-complete');
		native('destroy-requested');
		hook('destroyed');
		native('destroy-request-returned', { detail: 'success is request result only' });
		if (id === 'l06-destroy') {
			gate();
		}
		native('destroyed-delivered', {
			detail: 'exact native Destroyed observation delivered to shared model',
		});
		if (id === 'l03-fast') {
			native('fast-complete-without-status');
		}
		if (id === 'l04-hidden' || id === 'l04-other-application') {
			native('status-destroy-requested', { document: STATUS });
			note('native-hook', 'destroyed', { document: STATUS });
			native('status-destroy-request-returned', { document: STATUS });
		}
	}
	note('fixture-failpoint', 'test-termination-permit');
	const assertions = variant.assertions.map((name) => {
		const used = new Set();
		const expected = name === 'held-barrier-blocks-next-stage' ? PROOFS[name][id] : PROOFS[name];
		const evidence = expected.map(([origin, kind]) => {
			let entries = trace.filter((entry) => entry.origin === origin && entry.kind === kind);
			if (name === 'stale-acceptance-rejected' && kind === 'generated-text-hash') {
				entries = entries.slice(-1);
			}
			const entry = entries.find((entry) => !used.has(entry.sequence));
			assert.ok(entry, `${id}: missing test fixture ${kind}`);
			used.add(entry.sequence);
			return entry.sequence;
		});
		return { name, passed: true, evidence };
	});
	return {
		schema: 'writers-ide.bundled-lifecycle/1',
		runId,
		variant: id,
		status: 'passed',
		gracefulCleanupComplete: variant.expectedDisposition === 'graceful',
		termination: variant.expectedDisposition,
		registryUsed: false,
		realHostCleanup: false,
		qualification: false,
		...HASHES,
		assertions,
		trace,
		gates: [...GATES],
		error: null,
	};
}
function validate(report, extra = {}) {
	const variant = variantFor(report.variant);
	return validateLifecycleReport(JSON.stringify(report), {
		variant,
		runId: RUN,
		expectedHashes: HASHES,
		supervisor: { ...SUPERVISOR, expectedCode: variant.expectedDisposition === 'graceful' ? 0 : 2 },
		...extra,
	});
}
function entry(report, kind) {
	const found = report.trace.find((row) => row.kind === kind);
	assert.ok(found, `Missing ${kind}`);
	return found;
}

const expectedCatalogIds = [
	'l01-cancel',
	'l01-stale',
	'l01-window-control',
	'l02-lost-reply',
	'l03-fast',
	'l04-hidden',
	'l04-other-application',
	'l05-failure',
	'l05-pending',
	'l05-stall',
	'l06-front',
	'l06-native',
	'l06-destroy',
	'l06-old-incarnation-replay',
	'l07-creation-refusal',
	'l07-completion-loss',
	'l07-destroy-during-create',
	'l08-reopen-frontend',
	'l08-reopen-native',
	'l09-before-create',
	'l09-during-create',
	'l09-before-admit',
	'l09-before-show',
	'l09-show-success',
	'l09-show-uncertain',
	'l10-last-window',
	'l10-fixture-quit',
	'l10-application-quit',
	'l10-dock-quit',
	'l10-dock-reopen-hidden',
	'l10-dock-reopen-idle',
	'l11-reload-before-attach',
	'l11-reload-after-attach',
	'l11-same-url-replacement',
	'l11-redirect',
	'l11-history-restoration',
	'l11-iframe',
	'l11-popup',
	'l11-same-document',
	'l12-unexpected-destroy',
	'l12-force-before-accept',
	'l12-force-foreign-caller',
	'l12-force-cancel',
	'l12-force-expiry',
	'l12-force-stale',
	'l12-force-confirm',
	'l12-renderer-crash',
];
test('frozen complete 47-variant catalog covers all twelve families and fixed platforms', () => {
	assert.deepEqual(
		CATALOG.variants.map((row) => row.id),
		expectedCatalogIds,
	);
	assert.equal(CATALOG.variants.length, 47);
	assert.equal(new Set(CATALOG.variants.map((row) => row.family)).size, 12);
	assert.equal(smoke.length, 10);
	assert.equal(implemented.length, 13);
	assert.equal(variantFor('l04-other-application').manual, true);
	assert.ok(Object.isFrozen(SMOKE_IDS));
	assert.deepEqual(SMOKE_IDS, [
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
	assert.deepEqual(
		smoke.filter((row) => row.manual).map((row) => row.id),
		['l01-window-control', 'l05-stall'],
	);
	assert.ok(Object.isFrozen(CATALOG.variants[0].assertions));
	for (const row of CATALOG.variants) {
		assert.deepEqual(
			row.platforms,
			row.id.includes('dock-') ? ['darwin'] : ['darwin', 'win32', 'linux'],
		);
	}
});
test('catalog implemented IDs and required assertions agree with exact native sources', async () => {
	const base = new URL('./src-tauri/src/lifecycle_fixture/', import.meta.url);
	const module = await readFile(new URL('mod.rs', base), 'utf8');
	const implementedBlock = /pub const IMPLEMENTED:[\s\S]*?= &\[([\s\S]*?)\];/.exec(module);
	assert.ok(implementedBlock);
	const nativeIds = [...implementedBlock[1].matchAll(/"([^"]+)"/g)].map((match) => match[1]);
	assert.deepEqual(
		implemented.map((row) => row.id),
		nativeIds,
	);
	const report = await readFile(new URL('report.rs', base), 'utf8');
	const rootFields = /pub struct Report \{([\s\S]*?)\n\}/.exec(report);
	assert.ok(rootFields);
	const nativeFields = [...rootFields[1].matchAll(/pub ([a-z_0-9]+):/g)].map((match) =>
		match[1].replace(/_([a-z])/g, (_whole, character) => character.toUpperCase()),
	);
	assert.deepEqual(Object.keys(fixture()).sort(), nativeFields.sort());
	const required = report.split('impl Recorder')[0].split('pub fn required_assertions')[1];
	const arms = [...required.matchAll(/((?:"[^"]+"\s*\|?\s*)+)=>\s*&\[([\s\S]*?)\]/g)];
	const namesById = new Map();
	for (const arm of arms) {
		const ids = [...arm[1].matchAll(/"([^"]+)"/g)].map((match) => match[1]);
		const names = [...arm[2].matchAll(/"([^"]+)"/g)].map((match) => match[1]);
		for (const id of ids) {
			namesById.set(id, names);
		}
	}
	assert.equal(namesById.size, 13);
	for (const row of implemented) {
		assert.deepEqual(row.assertions, namesById.get(row.id));
	}
	const assertions = await readFile(new URL('assertions.rs', base), 'utf8');
	for (const detail of Object.values(SLICE_DETAILS)) {
		assert.ok(
			assertions.includes(JSON.stringify(detail)),
			`Native fixed detail differs: ${detail}`,
		);
	}
	function verifyNativeProof(name, proof, variant) {
		const start = assertions.indexOf(`"${name}"`);
		assert.ok(start >= 0, name);
		let arm = assertions.slice(start);
		if (variant) {
			const variantStart = arm.indexOf(`"${variant}"`);
			assert.ok(variantStart >= 0, `${name}: missing ${variant}`);
			arm = arm.slice(variantStart);
		}
		const body = arm.split('=>')[1].split(']')[0];
		const nativeProof = [...body.matchAll(/\("([^"]+)", "([^"]+)"\)/g)].map((match) => [
			match[1],
			match[2],
		]);
		assert.deepEqual(proof, nativeProof, `${name}/${variant ?? 'shared'}: native proof changed`);
	}
	for (const [name, definition] of Object.entries(PROOFS)) {
		if (Array.isArray(definition)) {
			verifyNativeProof(name, definition);
		} else {
			for (const [variant, proof] of Object.entries(definition)) {
				verifyNativeProof(name, proof, variant);
			}
		}
	}
});
test('exclusive selectors preserve no-argument behavior and accept every exact catalog ID', () => {
	assert.equal(parseLifecycleSelector([]), null);
	for (const selector of ['smoke', 'all', ...expectedCatalogIds]) {
		assert.equal(parseLifecycleSelector([`--lifecycle=${selector}`]), selector);
	}
	for (const args of [
		['--lifecycle'],
		['--lifecycle='],
		['--lifecycle=unknown'],
		['--lifecycle=SMOKE'],
		['--enablement=normal'],
		['--lifecycle=smoke', '--lifecycle=all'],
		['--lifecycle=l03-fast', '--enablement=normal'],
		['--lifecycle=all', '--anything'],
	]) {
		assert.throws(() => parseLifecycleSelector(args));
	}
});
test('catalog validation rejects duplicates, missing families, excess variants and empty planned assertions', () => {
	for (const mutate of [
		(value) => {
			value.variants.push(value.variants[0]);
		},
		(value) => {
			value.variants = value.variants.filter((row) => row.family !== 'L12');
		},
		(value) => {
			value.variants.push(...value.variants);
		},
		(value) => {
			value.variants[3].assertions = [];
		},
		(value) => {
			value.variants[3].platforms = ['darwin', 'darwin'];
		},
		(value) => {
			value.variants[3].extra = true;
		},
	]) {
		const catalog = structuredClone(CATALOG);
		mutate(catalog);
		assert.throws(() => validateCatalog(catalog));
	}
});
test('strict JSON rejects duplicate fields at every depth, escaped duplicates and deep data', () => {
	for (const raw of [
		'{"a":1,"a":2}',
		'{"a":{"x":1,"x":2}}',
		'[{"x":1,"\\u0078":2}]',
		'['.repeat(66) + '0' + ']'.repeat(66),
	]) {
		assert.throws(() => parseStrictJson(raw));
	}
	assert.deepEqual(parseStrictJson('{"a":[{},[],"quote\\\"",true,null,-12.3e2]}'), {
		a: [{}, [], 'quote"', true, null, -1230],
	});
	assert.throws(() => parseStrictJson(' '.repeat(LIMITS.report) + '{}'), /limit/);
});
for (const variant of implemented) {
	test(`native-compatible portable proof accepts ${variant.id} without qualification`, () => {
		const report = validate(fixture(variant.id));
		assert.equal(report.qualification, false);
		assert.equal(report.gracefulCleanupComplete, variant.expectedDisposition === 'graceful');
	});
}
const invalidReports = [
	[
		'legacy schema',
		(r) => {
			r.schema = 'writers-ide.application-integration/1';
		},
	],
	[
		'unknown root field',
		(r) => {
			r.engineVersion = 'fabricated';
		},
	],
	[
		'missing root field',
		(r) => {
			delete r.error;
		},
	],
	[
		'qualification claim',
		(r) => {
			r.qualification = true;
		},
	],
	[
		'registry claim',
		(r) => {
			r.registryUsed = true;
		},
	],
	[
		'host cleanup claim',
		(r) => {
			r.realHostCleanup = true;
		},
	],
	[
		'wrong run ID',
		(r) => {
			r.runId = '2'.repeat(32);
		},
	],
	[
		'missing native hash',
		(r) => {
			r.nativeSourceSha256 = null;
		},
	],
	[
		'stale binary',
		(r) => {
			r.nativeSourceSha256 = '3'.repeat(64);
		},
	],
	[
		'frontend mismatch',
		(r) => {
			r.frontendSourceSha256 = '3'.repeat(64);
		},
	],
	[
		'invalid hash',
		(r) => {
			r.frontendSourceSha256 = 'NO';
		},
	],
	[
		'missing assertion',
		(r) => {
			r.assertions.pop();
		},
	],
	[
		'duplicate assertion',
		(r) => {
			r.assertions[1] = r.assertions[0];
		},
	],
	[
		'unproved assertion',
		(r) => {
			r.assertions[0].passed = false;
		},
	],
	[
		'unreferenced evidence',
		(r) => {
			r.assertions[0].evidence = ['999'];
		},
	],
	[
		'noncanonical evidence reference',
		(r) => {
			r.assertions[0].evidence = [6];
		},
	],
	[
		'frontend destruction forgery',
		(r) => {
			entry(r, 'destroyed').origin = 'application-report';
		},
	],
	[
		'failpoint sentinel forgery',
		(r) => {
			entry(r, 'native-sentinel-complete').origin = 'fixture-failpoint';
		},
	],
	[
		'reordered proof',
		(r) => {
			r.assertions.find((a) => a.name === 'separate-graceful-barriers').evidence.reverse();
		},
	],
	[
		'foreign destruction',
		(r) => {
			entry(r, 'destroyed').document = STATUS;
		},
	],
	[
		'wrong cleanup attempt',
		(r) => {
			entry(r, 'provider-complete').attempt = 'f'.repeat(32);
		},
	],
	[
		'wrong cleanup generation',
		(r) => {
			entry(r, 'native-sentinel-complete').generation = '2';
		},
	],
	[
		'noncanonical sequence',
		(r) => {
			r.trace[0].sequence = '01';
		},
	],
	[
		'noncanonical time',
		(r) => {
			r.trace[0].elapsedMs = '1.0';
		},
	],
	[
		'reordered time',
		(r) => {
			entry(r, 'provider-complete').elapsedMs = '0';
		},
	],
	[
		'counter overflow',
		(r) => {
			r.trace[0].generation = '18446744073709551616';
		},
	],
	[
		'extra trace field',
		(r) => {
			r.trace[0].trusted = true;
		},
	],
	[
		'trace overflow',
		(r) => {
			r.trace = Array(513).fill(r.trace[0]);
		},
	],
	[
		'entry overflow',
		(r) => {
			r.trace[0].detail = 'x'.repeat(2048);
		},
	],
	[
		'missing gates',
		(r) => {
			r.gates = [];
		},
	],
	[
		'missing crash gate',
		(r) => {
			r.gates.shift();
		},
	],
	[
		'graceful relabelled incomplete',
		(r) => {
			r.termination = 'expected-incomplete';
			r.gracefulCleanupComplete = false;
		},
	],
	[
		'fast timing threshold',
		(r) => {
			entry(r, 'fast-complete-without-status').elapsedMs = '5100';
			r.trace.at(-1).elapsedMs = '5101';
		},
	],
];
for (const [name, mutate] of invalidReports) {
	test(`report rejects ${name}`, () => {
		const report = fixture();
		mutate(report);
		assert.throws(() => validate(report));
	});
}
// Rebind assertion references after mutations so rejection cannot rely on stale
// ordinals or non-monotonic timestamps in these synthetic verifier inputs.
function rewriteTrace(report, trace, { preserveTiming = false } = {}) {
	const referencedEntries = report.assertions.map((assertion) =>
		assertion.evidence.map((sequence) => report.trace.find((entry) => entry.sequence === sequence)),
	);
	report.trace = trace;
	let elapsed = 0n;
	for (let index = 0; index < trace.length; index++) {
		trace[index].sequence = String(index + 1);
		if (preserveTiming) {
			const time = BigInt(trace[index].elapsedMs);
			if (time > elapsed) {
				elapsed = time;
			}
			trace[index].elapsedMs = elapsed.toString();
		} else {
			trace[index].elapsedMs = String(100 + index);
		}
	}
	for (let index = 0; index < report.assertions.length; index++) {
		report.assertions[index].evidence = referencedEntries[index].map((entry) => entry.sequence);
	}
}
function moveGroupBefore(report, kinds, targetKind) {
	const group = report.trace.filter((entry) => kinds.includes(entry.kind));
	const rest = report.trace.filter((entry) => !kinds.includes(entry.kind));
	const target = rest.findIndex((entry) => entry.kind === targetKind);
	assert.ok(target >= 0, targetKind);
	rest.splice(target, 0, ...group);
	rewriteTrace(report, rest);
}
const gateKinds = ['gate-held', 'held-barrier-owner-retained', 'gate-released'];
for (const id of ['l06-front', 'l06-native', 'l06-destroy']) {
	test(`${id} rejects gate groups moved past destruction/model delivery with updated ordinals`, () => {
		const report = fixture(id);
		moveGroupBefore(report, gateKinds, 'test-termination-permit');
		assert.throws(
			() => validate(report),
			/Reordered assertion evidence|Held barrier outside required stage/,
		);
	});
	for (const missingKind of gateKinds) {
		test(`${id} rejects missing ${missingKind}`, () => {
			const report = fixture(id);
			const remaining = report.trace.filter((entry) => entry.kind !== missingKind);
			rewriteTrace(report, remaining);
			assert.throws(() => validate(report));
		});
	}
	for (const duplicateKind of [...gateKinds, 'complete-group']) {
		test(`${id} rejects duplicate ${duplicateKind}`, () => {
			const report = fixture(id);
			const selectedKinds = duplicateKind === 'complete-group' ? gateKinds : [duplicateKind];
			const group = report.trace.filter((entry) => selectedKinds.includes(entry.kind));
			const duplicates = structuredClone(group);
			const trace = [...report.trace];
			trace.splice(trace.length - 1, 0, ...duplicates);
			rewriteTrace(report, trace);
			assert.throws(() => validate(report), /Missing or duplicate/);
		});
	}
	for (const [name, mutate] of [
		[
			'foreign barrier detail',
			(r) => {
				entry(r, 'gate-held').detail =
					id === 'l06-front'
						? 'hold joined native sentinel delivery'
						: 'hold frontend completion delivery';
			},
		],
		[
			'foreign workspace',
			(r) => {
				entry(r, 'gate-released').document = STATUS;
			},
		],
		[
			'foreign attempt',
			(r) => {
				entry(r, 'gate-released').attempt = 'f'.repeat(32);
			},
		],
		[
			'foreign generation',
			(r) => {
				entry(r, 'held-barrier-owner-retained').generation = '9';
			},
		],
		[
			'forged release origin',
			(r) => {
				entry(r, 'gate-released').origin = 'application-report';
			},
		],
		[
			'unproved observation detail',
			(r) => {
				entry(r, 'held-barrier-owner-retained').detail = 'no owner check';
			},
		],
		[
			'wrong release detail',
			(r) => {
				entry(r, 'gate-released').detail = 'released before observation';
			},
		],
	]) {
		test(`${id} rejects ${name}`, () => {
			const report = fixture(id);
			mutate(report);
			assert.throws(() => validate(report));
		});
	}
	for (const [name, kinds, target] of [
		['observation before hold', ['held-barrier-owner-retained'], 'gate-held'],
		['release before observation', ['gate-released'], 'held-barrier-owner-retained'],
	]) {
		test(`${id} rejects ${name} with updated ordinals`, () => {
			const report = fixture(id);
			moveGroupBefore(report, kinds, target);
			assert.throws(
				() => validate(report),
				/Reordered assertion evidence|Held barrier outside required stage/,
			);
		});
	}
}
for (const [id, boundary] of [
	['l06-front', 'provider-complete'],
	['l06-native', 'native-sentinel-started'],
	['l06-destroy', 'destroyed'],
]) {
	test(`${id} rejects a gate held before ${boundary}`, () => {
		const report = fixture(id);
		moveGroupBefore(report, gateKinds, boundary);
		assert.throws(
			() => validate(report),
			/Reordered assertion evidence|Held barrier outside required stage/,
		);
	});
}
test('native gate cannot be armed before the actual joined-completion record', () => {
	const report = fixture('l06-native');
	moveGroupBefore(report, gateKinds, 'native-sentinel-joined');
	assert.throws(
		() => validate(report),
		/Reordered assertion evidence|Held barrier outside required stage/,
	);
});
for (const [id, kind] of [
	['l06-native', 'native-sentinel-joined'],
	['l06-destroy', 'destroyed-delivered'],
]) {
	for (const [name, mutate] of [
		[
			'missing',
			(r) => {
				const remaining = r.trace.filter((entry) => entry.kind !== kind);
				rewriteTrace(r, remaining);
			},
		],
		[
			'forged origin',
			(r) => {
				entry(r, kind).origin = 'application-report';
			},
		],
		[
			'foreign workspace',
			(r) => {
				entry(r, kind).document = STATUS;
			},
		],
		[
			'foreign attempt',
			(r) => {
				entry(r, kind).attempt = 'f'.repeat(32);
			},
		],
		[
			'foreign generation',
			(r) => {
				entry(r, kind).generation = '9';
			},
		],
		[
			'wrong detail',
			(r) => {
				entry(r, kind).detail = 'not actual native delivery';
			},
		],
		[
			'duplicate',
			(r) => {
				const duplicate = structuredClone(entry(r, kind));
				const trace = [...r.trace];
				trace.splice(trace.length - 1, 0, duplicate);
				rewriteTrace(r, trace);
			},
		],
	]) {
		test(`${id} rejects ${name} ${kind}`, () => {
			const report = fixture(id);
			mutate(report);
			assert.throws(
				() => validate(report),
				/Missing or duplicate|Wrong evidence binding|provenance or barrier detail|Assertion lacks direct source-labelled evidence/,
			);
		});
	}
}
test('native gate cannot release after native completion delivery even before destruction', () => {
	const report = fixture('l06-native');
	moveGroupBefore(report, gateKinds, 'destroy-requested');
	assert.throws(
		() => validate(report),
		/Reordered assertion evidence|Held barrier outside required stage/,
	);
});
test('destroy gate requires exact native model-delivery completion after release', () => {
	for (const mutate of [
		(r) => {
			const remaining = r.trace.filter((entry) => entry.kind !== 'destroyed-delivered');
			rewriteTrace(r, remaining);
		},
		(r) => {
			entry(r, 'destroyed-delivered').origin = 'application-report';
		},
		(r) => {
			entry(r, 'destroyed-delivered').document = STATUS;
		},
		(r) => {
			entry(r, 'destroyed-delivered').attempt = 'f'.repeat(32);
		},
		(r) => {
			entry(r, 'destroyed-delivered').detail = 'not delivered';
		},
	]) {
		const report = fixture('l06-destroy');
		mutate(report);
		assert.throws(
			() => validate(report),
			/destroyed-delivered|Wrong evidence binding|Assertion lacks direct source-labelled evidence/,
		);
	}
});
for (const id of smoke
	.filter((variant) => variant.expectedDisposition === 'graceful')
	.map((variant) => variant.id)) {
	test(`${id} rejects destruction callback before request with updated ordinals`, () => {
		const report = fixture(id);
		moveGroupBefore(report, ['destroyed'], 'destroy-requested');
		assert.throws(() => validate(report), /Destruction preceded destroy request/);
	});
	test(`${id} rejects request return before request with updated ordinals`, () => {
		const report = fixture(id);
		moveGroupBefore(report, ['destroy-request-returned'], 'destroy-requested');
		assert.throws(() => validate(report), /Reordered assertion evidence/);
	});
	for (const detail of ['destroy request failed', 'success', 'synthetic portable test']) {
		test(`${id} rejects unverified destroy result: ${detail}`, () => {
			const report = fixture(id);
			entry(report, 'destroy-request-returned').detail = detail;
			assert.throws(() => validate(report), /native successful result/);
		});
	}
	test(`${id} allows callback after return as well as callback before return`, () => {
		const callbackBeforeReturn = fixture(id);
		validate(callbackBeforeReturn);
		const callbackAfterReturn = fixture(id);
		moveGroupBefore(callbackAfterReturn, ['destroy-request-returned'], 'destroyed');
		validate(callbackAfterReturn);
	});
}

test('Destroyed may precede destroy() return, but neither can precede the native sentinel', () => {
	const report = fixture();
	assert.ok(
		Number(entry(report, 'destroyed').sequence) <
			Number(entry(report, 'destroy-request-returned').sequence),
	);
	validate(report);
	const proof = report.assertions.find((a) => a.name === 'separate-graceful-barriers');
	proof.evidence[6] = entry(report, 'close-veto').sequence;
	assert.throws(() => validate(report));
});
test('negative reports require code 2 and independent supervisor cleanup, not report claims', () => {
	for (const supervisor of [
		undefined,
		{ ...SUPERVISOR, expectedCode: 0 },
		{ ...SUPERVISOR, expectedCode: 2, processTreeCleaned: false },
		{ ...SUPERVISOR, expectedCode: 2, expectedCodeVerified: false },
		{ ...SUPERVISOR, expectedCode: 2, deadlineExceeded: true },
	]) {
		assert.throws(() => validate(fixture('l05-pending'), { supervisor }));
	}
	const report = fixture('l05-pending');
	report.gracefulCleanupComplete = true;
	assert.throws(() => validate(report));
});
function statusEntry(report, kind) {
	const creation = ['creation-reserved', 'creation-returned', 'visible'].includes(kind);
	const found = report.trace.find(
		(entry) => entry.kind === kind && (!creation || entry.detail === 'status'),
	);
	assert.ok(found, `Missing status ${kind}`);
	return found;
}
function moveStatusBefore(report, kind, targetKind) {
	const moved = statusEntry(report, kind);
	const target = statusEntry(report, targetKind);
	const remaining = report.trace.filter((entry) => entry !== moved);
	const index = remaining.indexOf(target);
	assert.ok(index >= 0);
	remaining.splice(index, 0, moved);
	rewriteTrace(report, remaining, { preserveTiming: true });
}
const statusKinds = [
	'creation-reserved',
	'creation-returned',
	'visible',
	'status-ready',
	'keep-waiting',
	'keep-waiting-observed',
];
for (const id of ['l05-failure', 'l05-pending', 'l05-stall']) {
	for (const kind of statusKinds) {
		for (const field of ['document', 'attempt', 'generation', 'origin']) {
			test(`${id} rejects foreign status ${kind} ${field}`, () => {
				const report = fixture(id);
				const record = statusEntry(report, kind);
				record[field] =
					field === 'generation' ? '9' : field === 'origin' ? 'fixture-failpoint' : 'f'.repeat(32);
				assert.throws(() => validate(report));
			});
		}
		test(`${id} rejects duplicate status ${kind} with refreshed references`, () => {
			const report = fixture(id);
			const original = statusEntry(report, kind);
			const duplicate = structuredClone(original);
			const trace = [...report.trace];
			trace.splice(trace.indexOf(original) + 1, 0, duplicate);
			rewriteTrace(report, trace, { preserveTiming: true });
			assert.throws(() => validate(report), /Missing or duplicate|Status ownership/);
		});
	}
	for (const kind of ['creation-returned', 'status-ready']) {
		test(`${id} rejects missing status ${kind}`, () => {
			const report = fixture(id);
			const missing = statusEntry(report, kind);
			const remaining = report.trace.filter((entry) => entry !== missing);
			rewriteTrace(report, remaining, { preserveTiming: true });
			assert.throws(() => validate(report), /Missing or duplicate status/);
		});
	}
	for (const [kind, target] of [
		['creation-reserved', 'status-requested'],
		['creation-returned', 'creation-reserved'],
		['visible', 'creation-returned'],
		['status-ready', 'visible'],
		['keep-waiting', 'status-ready'],
		['keep-waiting', 'visible'],
		['visible', 'keep-waiting-observed'],
		['status-ready', 'keep-waiting-observed'],
	]) {
		test(`${id} rejects status ${kind} moved before ${target} with refreshed ordinals`, () => {
			const report = fixture(id);
			moveStatusBefore(report, kind, target);
			assert.throws(() => validate(report), /Status creation, readiness or interaction reordered/);
		});
	}
	test(`${id} rejects interactions bound together but not to their reserved status document`, () => {
		const report = fixture(id);
		for (const kind of ['status-ready', 'keep-waiting', 'keep-waiting-observed']) {
			statusEntry(report, kind).document = 'f'.repeat(32);
		}
		assert.throws(() => validate(report), /Wrong evidence binding/);
	});
	test(`${id} accepts a consistently rebound status identity without hardcoded document IDs`, () => {
		const report = fixture(id);
		for (const kind of statusKinds) {
			statusEntry(report, kind).document = 'f'.repeat(32);
		}
		validate(report);
	});
}
function gracefulStatusFixture(withReady) {
	const report = fixture('l01-cancel');
	const accepted = entry(report, 'accepted-fenced-generation');
	function record(origin, kind, document, detail) {
		return { ...accepted, origin, kind, document, detail };
	}
	const status = [
		record(
			'native-observation',
			'status-requested',
			WORKSPACE,
			'shared model effect; native scheduler or failure transition',
		),
		record('native-observation', 'creation-reserved', STATUS, 'status'),
		record('native-observation', 'creation-returned', STATUS, 'status'),
		record('native-observation', 'visible', STATUS, 'status'),
	];
	if (withReady) {
		status.push(record('application-report', 'status-ready', STATUS, 'independent document ready'));
	}
	const trace = [...report.trace];
	trace.splice(trace.indexOf(entry(report, 'hidden')) + 1, 0, ...status);
	const terminal = trace.indexOf(entry(report, 'test-termination-permit'));
	trace.splice(
		terminal,
		0,
		record(
			'native-observation',
			'status-destroy-requested',
			STATUS,
			'workspace released; await separate status Destroyed callback',
		),
		record('native-hook', 'destroyed', STATUS, 'exact pre-registered native label'),
		record(
			'native-observation',
			'status-destroy-request-returned',
			STATUS,
			'request result only; not actual status destruction',
		),
	);
	rewriteTrace(report, trace);
	const requested = trace.indexOf(status[0]);
	for (let index = requested; index < trace.length; index++) {
		trace[index].elapsedMs = String(Number(trace[index].elapsedMs) + 5000);
	}
	return report;
}
for (const withReady of [false, true]) {
	test(`graceful status with ${withReady ? 'observed readiness' : 'no interaction or readiness'} retains its exact reserved identity`, () => {
		validate(gracefulStatusFixture(withReady));
	});
}

const cleanupKinds = [
	'hidden',
	'consumer-complete',
	'provider-complete',
	'native-sentinel-started',
	'native-sentinel-joined',
	'native-sentinel-complete',
	'destroy-requested',
	'destroy-request-returned',
	'destroyed-delivered',
];
for (const variant of smoke.filter((variant) => variant.expectedDisposition === 'graceful')) {
	for (const kind of cleanupKinds) {
		test(`${variant.id} rejects duplicate one-shot ${kind} with refreshed references`, () => {
			const report = fixture(variant.id);
			const original = entry(report, kind);
			const duplicate = structuredClone(original);
			const trace = [...report.trace];
			trace.splice(trace.indexOf(original) + 1, 0, duplicate);
			rewriteTrace(report, trace);
			assert.throws(() => validate(report), /Missing or duplicate/);
		});
	}
	for (const selectDuplicate of [false, true]) {
		test(`${variant.id} rejects duplicate consumer even when assertion selects ${selectDuplicate ? 'second' : 'first'} record`, () => {
			const report = fixture(variant.id);
			const original = entry(report, 'consumer-complete');
			const duplicate = structuredClone(original);
			const trace = [...report.trace];
			trace.splice(trace.indexOf(original) + 1, 0, duplicate);
			rewriteTrace(report, trace);
			if (selectDuplicate) {
				for (const assertion of report.assertions) {
					assertion.evidence = assertion.evidence.map((sequence) =>
						sequence === original.sequence ? duplicate.sequence : sequence,
					);
				}
			}
			assert.throws(() => validate(report), /Missing or duplicate consumer-complete/);
		});
	}
	test(`${variant.id} rejects an extra consumer record with forged origin`, () => {
		const report = fixture(variant.id);
		const original = entry(report, 'consumer-complete');
		const duplicate = { ...original, origin: 'native-observation' };
		const trace = [...report.trace];
		trace.splice(trace.indexOf(original) + 1, 0, duplicate);
		rewriteTrace(report, trace);
		assert.throws(() => validate(report), /Missing or duplicate consumer-complete/);
	});
}
for (const [id, kinds] of [
	['l05-failure', ['consumer-cleanup-failed', 'missing-barrier-owner-retained']],
	['l05-pending', ['missing-barrier-owner-retained']],
	[
		'l05-stall',
		['workspace-stall-started', 'workspace-stall-finished', 'missing-barrier-owner-retained'],
	],
]) {
	for (const kind of kinds) {
		test(`${id} rejects duplicate one-shot ${kind}`, () => {
			const report = fixture(id);
			const original = entry(report, kind);
			const duplicate = structuredClone(original);
			const trace = [...report.trace];
			trace.splice(trace.indexOf(original) + 1, 0, duplicate);
			rewriteTrace(report, trace, { preserveTiming: true });
			assert.throws(() => validate(report), /Missing or duplicate/);
		});
	}
}
for (const id of ['l01-cancel', 'l01-window-control']) {
	test(`${id} retains both close attempts, their distinct decisions and multiple text hashes`, () => {
		const report = fixture(id);
		const decisions = report.trace.filter((entry) => entry.kind === 'visible-decision');
		assert.equal(decisions.length, 2);
		assert.notEqual(decisions[0].attempt, decisions[1].attempt);
		assert.equal(report.trace.filter((entry) => entry.kind === 'close-veto').length, 2);
		assert.equal(report.trace.filter((entry) => entry.kind === 'generated-text-hash').length, 2);
		validate(report);
	});
}

test('status threshold, immediate failure, caller identity and stall reply ordering are checked', () => {
	for (const [id, mutate] of [
		[
			'l05-pending',
			(r) => {
				entry(r, 'accepted-fenced-generation').elapsedMs = '500';
			},
		],
		[
			'l05-failure',
			(r) => {
				entry(r, 'consumer-cleanup-failed').elapsedMs = '1';
			},
		],
		[
			'l05-pending',
			(r) => {
				entry(r, 'keep-waiting').document = WORKSPACE;
			},
		],
		[
			'l05-pending',
			(r) => {
				entry(r, 'keep-waiting-observed').attempt = 'd'.repeat(32);
			},
		],
		[
			'l05-pending',
			(r) => {
				entry(r, 'visible').document = STATUS;
				entry(r, 'visible').detail = 'status';
				r.trace.find(
					(e) => e.kind === 'visible' && e.document === STATUS && e.sequence !== '3',
				).origin = 'application-report';
			},
		],
		[
			'l05-stall',
			(r) => {
				const a = r.assertions.find((a) => a.name === 'keep-waiting-during-workspace-stall');
				[a.evidence[2], a.evidence[3]] = [a.evidence[3], a.evidence[2]];
			},
		],
		[
			'l05-stall',
			(r) => {
				entry(r, 'keep-waiting-observed').document = WORKSPACE;
			},
		],
		[
			'l05-stall',
			(r) => {
				entry(r, 'workspace-stall-finished').elapsedMs = '18000';
			},
		],
		[
			'l05-pending',
			(r) => {
				entry(r, 'missing-barrier-owner-retained').kind = 'native-sentinel-started';
			},
		],
	]) {
		const report = fixture(id);
		mutate(report);
		assert.throws(() => validate(report), id);
	}
});
const newCaseKinds = {
	'l02-lost-reply': [
		'cleanup-delivery-held',
		'accept-reply-withheld',
		'close-status-read',
		'duplicate-accept-no-effects',
		'late-cancel-refused',
		'close-recovery-observed',
		'cleanup-delivery-released',
	],
	'l04-hidden': [
		'hidden-ipc-scheduled',
		'hidden-ipc-completion-sent',
		'hidden-timer-observed',
		'hidden-ipc-observed',
		'hidden-check-released',
		'status-ready',
	],
	'l04-other-application': [
		'hidden-ipc-scheduled',
		'hidden-ipc-completion-sent',
		'hidden-timer-observed',
		'hidden-ipc-observed',
		'hidden-check-released',
		'hidden-probes-ready-sent',
		'operator-switched-application',
		'status-ready',
	],
};
for (const [id, kinds] of Object.entries(newCaseKinds)) {
	for (const kind of kinds) {
		for (const mutation of ['missing', 'extra', 'origin', 'document', 'attempt', 'generation']) {
			test(`${id} rejects ${mutation} ${kind} independently of passed flags`, () => {
				const report = fixture(id);
				const target = entry(report, kind);
				if (mutation === 'missing') {
					rewriteTrace(
						report,
						report.trace.filter((row) => row !== target),
						{ preserveTiming: true },
					);
				} else if (mutation === 'extra') {
					const trace = [...report.trace];
					trace.splice(trace.indexOf(target), 0, { ...target });
					rewriteTrace(report, trace, { preserveTiming: true });
				} else if (mutation === 'origin') {
					target.origin =
						target.origin === 'application-report' ? 'native-observation' : 'application-report';
				} else if (mutation === 'document') {
					target.document = 'f'.repeat(32);
				} else if (mutation === 'attempt') {
					target.attempt = 'e'.repeat(32);
				} else {
					target.generation = '0';
				}
				assert.throws(() => validate(report));
			});
		}
	}
	for (const kind of kinds.filter((kind) => SLICE_DETAILS[kind])) {
		test(`${id} rejects changed fixed detail for ${kind}`, () => {
			for (const detail of [
				'arbitrary report',
				'{"state":{"outcome":"accepted"}}',
				'native observed another application',
			]) {
				const report = fixture(id);
				entry(report, kind).detail = detail;
				assert.throws(() => validate(report));
			}
		});
	}
	for (const key of ['gracefulCleanupComplete', 'qualification']) {
		test(`${id} cannot relabel graceful cleanup or qualification through ${key}`, () => {
			const report = fixture(id);
			report[key] = !report[key];
			assert.throws(() => validate(report));
		});
	}
	test(`${id} still requires all common graceful barriers`, () => {
		for (const kind of [
			'consumer-complete',
			'provider-complete',
			'native-sentinel-complete',
			'destroyed-delivered',
		]) {
			const report = fixture(id);
			rewriteTrace(
				report,
				report.trace.filter((row) => row !== entry(report, kind)),
				{ preserveTiming: true },
			);
			assert.throws(() => validate(report), kind);
		}
	});
}
for (const readIndex of [0, 1]) {
	for (const [label, detail] of [
		[
			'extra field',
			'{"outcome":"accepted","acceptedGeneration":"1","host":"pending","drain":"not-requested","destroyed":false,"extra":0}',
		],
		[
			'missing nullable field',
			'{"outcome":"accepted","host":"pending","drain":"not-requested","destroyed":false}',
		],
		[
			'duplicate field',
			'{"outcome":"accepted","outcome":"accepted","acceptedGeneration":"1","host":"pending","drain":"not-requested","destroyed":false}',
		],
		[
			'whitespace',
			' {"outcome":"accepted","acceptedGeneration":"1","host":"pending","drain":"not-requested","destroyed":false}',
		],
		[
			'reordered fields',
			'{"acceptedGeneration":"1","outcome":"accepted","host":"pending","drain":"not-requested","destroyed":false}',
		],
	]) {
		test(`retained close-status read ${readIndex + 1} rejects ${label}`, () => {
			const report = fixture('l02-lost-reply');
			report.trace.filter((row) => row.kind === 'close-status-read')[readIndex].detail = detail;
			assert.throws(() => validate(report));
		});
	}
	for (const [key, value] of [
		['outcome', 'awaiting'],
		['outcome', 'cancelled'],
		['acceptedGeneration', null],
		['acceptedGeneration', '0'],
		['acceptedGeneration', 1],
		['host', 'not-requested'],
		['host', 'complete'],
		['host', 'failed'],
		['drain', 'pending'],
		['drain', 'complete'],
		['destroyed', true],
		['destroyed', 'false'],
	]) {
		test(`retained close-status read ${readIndex + 1} rejects ${key}=${value}`, () => {
			const report = fixture('l02-lost-reply');
			const read = report.trace.filter((row) => row.kind === 'close-status-read')[readIndex];
			const state = JSON.parse(read.detail);
			state[key] = value;
			read.detail = JSON.stringify(state);
			assert.throws(() => validate(report));
		});
	}
}
function moveRecordBefore(report, moved, target) {
	const trace = report.trace.filter((row) => row !== moved);
	trace.splice(trace.indexOf(target), 0, moved);
	rewriteTrace(report, trace, { preserveTiming: true });
}
for (const [moved, target] of [
	['accept-reply-withheld', 'cleanup-delivery-held'],
	['duplicate-accept-no-effects', 'close-status-read'],
	['late-cancel-refused', 'duplicate-accept-no-effects'],
	['close-recovery-observed', 'late-cancel-refused'],
	['cleanup-delivery-released', 'close-recovery-observed'],
	['consumer-complete', 'cleanup-delivery-released'],
]) {
	test(`lost reply rejects ${moved} before ${target}`, () => {
		const report = fixture('l02-lost-reply');
		moveRecordBefore(report, entry(report, moved), entry(report, target));
		assert.throws(() => validate(report));
	});
}
for (const id of ['l04-hidden', 'l04-other-application']) {
	for (const kind of [
		'hidden-timer-observed',
		'hidden-ipc-observed',
		'hidden-ipc-completion-sent',
	]) {
		test(`${id} rejects early ${kind} with otherwise valid sequence`, () => {
			const report = fixture(id);
			const hiddenTime = BigInt(entry(report, 'hidden').elapsedMs);
			for (const row of report.trace) {
				if (BigInt(row.elapsedMs) >= 60000n) {
					row.elapsedMs = String(hiddenTime + 59999n);
				}
				if (row.kind === kind) {
					break;
				}
			}
			assert.throws(() => validate(report), /sixty/);
		});
	}
	for (const [moved, target] of [
		['hidden-ipc-observed', 'hidden-ipc-completion-sent'],
		['hidden-check-released', 'hidden-timer-observed'],
		['hidden-check-released', 'hidden-ipc-observed'],
		['consumer-complete', 'hidden-check-released'],
	]) {
		test(`${id} rejects ${moved} before ${target}`, () => {
			const report = fixture(id);
			moveRecordBefore(report, entry(report, moved), entry(report, target));
			assert.throws(() => validate(report));
		});
	}
	test(`${id} permits passive timer before delayed IPC event without wake traffic`, () => {
		const report = fixture(id);
		moveRecordBefore(
			report,
			entry(report, 'hidden-timer-observed'),
			entry(report, 'hidden-ipc-completion-sent'),
		);
		validate(report);
	});
	test(`${id} rejects an early passive timer even when native IPC is not early`, () => {
		const report = fixture(id);
		const timer = entry(report, 'hidden-timer-observed');
		timer.elapsedMs = String(BigInt(entry(report, 'hidden').elapsedMs) + 59999n);
		moveRecordBefore(report, timer, entry(report, 'hidden-ipc-completion-sent'));
		assert.throws(() => validate(report), /sixty/);
	});
	test(`${id} requires native five-second status and rejects a missing request`, () => {
		const early = fixture(id);
		entry(early, 'status-requested').elapsedMs = '5099';
		assert.throws(() => validate(early), /five|threshold/);
		const missing = fixture(id);
		rewriteTrace(
			missing,
			missing.trace.filter((row) => row.kind !== 'status-requested'),
			{ preserveTiming: true },
		);
		assert.throws(() => validate(missing));
	});
	test(`${id} accepts IPC continuation before passive timer`, () => {
		const report = fixture(id);
		moveRecordBefore(
			report,
			entry(report, 'hidden-ipc-observed'),
			entry(report, 'hidden-timer-observed'),
		);
		validate(report);
	});
	for (const kind of [
		'workspace-show',
		'poll',
		'evaluate-script',
		'hidden-ipc-start',
		'wake-probe',
		'visible',
	]) {
		test(`${id} rejects unapproved hidden traffic ${kind}`, () => {
			const report = fixture(id);
			const target = entry(report, 'hidden-ipc-scheduled');
			const trace = [...report.trace];
			trace.splice(trace.indexOf(target) + 1, 0, { ...target, kind });
			rewriteTrace(report, trace, { preserveTiming: true });
			assert.throws(() => validate(report));
		});
	}
}
for (const target of ['hidden-timer-observed', 'hidden-ipc-observed', 'status-ready']) {
	test(`manual readiness notification cannot precede ${target}`, () => {
		const report = fixture('l04-other-application');
		moveRecordBefore(report, entry(report, 'hidden-probes-ready-sent'), entry(report, target));
		assert.throws(() => validate(report));
	});
}
for (const target of [
	'hidden-timer-observed',
	'hidden-ipc-observed',
	'status-ready',
	'hidden-probes-ready-sent',
]) {
	test(`manual operator report cannot precede ${target}`, () => {
		const report = fixture('l04-other-application');
		moveRecordBefore(report, entry(report, 'operator-switched-application'), entry(report, target));
		assert.throws(() => validate(report));
	});
}
test('manual operator report cannot follow release or claim native external identity', () => {
	const report = fixture('l04-other-application');
	moveRecordBefore(
		report,
		entry(report, 'hidden-check-released'),
		entry(report, 'operator-switched-application'),
	);
	assert.throws(() => validate(report));
	const forged = fixture('l04-other-application');
	entry(forged, 'operator-switched-application').origin = 'native-observation';
	assert.throws(() => validate(forged));
});
test('new recovery and hidden evidence is forbidden in unrelated variants', () => {
	for (const kind of [
		...newCaseKinds['l02-lost-reply'],
		...newCaseKinds['l04-other-application'],
	].filter((kind) => kind !== 'status-ready')) {
		const report = fixture();
		const target = entry(report, 'hidden');
		const trace = [...report.trace];
		trace.splice(trace.indexOf(target) + 1, 0, { ...target, kind });
		rewriteTrace(report, trace, { preserveTiming: true });
		assert.throws(() => validate(report), kind);
	}
});
for (const id of Object.keys(newCaseKinds)) {
	test(`runner exact selector ${id} launches only its requested case`, async (t) => {
		const h = await harness(t, { args: [`--lifecycle=${id}`] });
		const result = await runLifecycle(h.options);
		assert.equal(result.ok, true);
		assert.equal(result.qualification, false);
		assert.equal(h.calls.length, 1);
		assert.deepEqual(
			result.runs.map((row) => row.id),
			[id],
		);
	});
}

test('result framing rejects duplicates, absent results, report overflow and process overflow', () => {
	const raw = JSON.stringify(fixture());
	assert.equal(parseLifecycleOutput(`diagnostic\n${RESULT_PREFIX}${raw}\n`), raw);
	for (const output of [
		'',
		raw,
		`${RESULT_PREFIX}${raw}\n${RESULT_PREFIX}${raw}`,
		`${RESULT_PREFIX}${' '.repeat(LIMITS.report)}{}`,
		'x'.repeat(LIMITS.output + 1),
	]) {
		assert.throws(() => parseLifecycleOutput(output));
	}
	assert.throws(() => encodeLifecycleAggregate({ data: 'x'.repeat(LIMITS.report) }), /Aggregate/);
});

async function harness(t, overrides = {}) {
	const base = await mkdtemp(path.join(tmpdir(), 'lifecycle-portable-test-'));
	t.after(() => rm(base, { recursive: true, force: true }));
	const scratchBase = path.join(base, 'scratch');
	await mkdir(scratchBase);
	const executable = path.join(base, 'innocuous-artifact');
	await writeFile(executable, 'not an application; never executed');
	const calls = [];
	let serial = 0;
	let builds = 0;
	const prepared = {
		executable,
		executableSha256: sha256(await readFile(executable)),
		expectedHashes: HASHES,
		metadata: { engineVersion: null, commit: null, dirty: null, dependencies: [] },
	};
	const options = {
		args: ['--lifecycle=l03-fast'],
		root: FIXTURE_ROOT,
		reportBase: path.join(base, 'reports'),
		scratchBase,
		platform: 'darwin',
		env: {},
		now: () => 100,
		id: () => {
			serial++;
			return serial.toString(16).padStart(32, '0');
		},
		prepareArtifacts: async () => {
			builds++;
			return prepared;
		},
		execute: async (command, args, executionOptions) => {
			calls.push({ command, args, options: executionOptions });
			assert.equal(command, executable);
			assert.equal(args[0], '--lifecycle-variant');
			const report = fixture(args[1], args[5]);
			const raw = JSON.stringify(report);
			await writeFile(path.join(args[3], 'report.json'), raw, { flag: 'wx' });
			return `${RESULT_PREFIX}${raw}\n`;
		},
		...overrides,
	};
	return { base, options, prepared, calls, builds: () => builds };
}
test('runner normal success uses injected supervisor, exact CLI, bounded sequential execution and outside-scratch evidence', async (t) => {
	const h = await harness(t);
	const result = await runLifecycle(h.options);
	assert.equal(result.ok, true);
	assert.equal(result.status, 'passed');
	assert.equal(result.qualification, false);
	assert.equal(result.engineVersion, null);
	assert.equal(result.exitCode, 0);
	assert.ok(result.unrunRequiredVariants.includes('l12-renderer-crash'));
	assert.equal(h.calls.length, 1);
	assert.equal(h.builds(), 1);
	const call = h.calls[0];
	assert.equal(call.options.budget, LIMITS.output);
	assert.equal(call.options.timeout, 160_000);
	assert.equal(call.options.expectedCode, 0);
	assert.equal(call.options.cwd, FIXTURE_ROOT);
	await assert.rejects(lstat(call.args[3]), /ENOENT/);
	const row = result.runs[0];
	const evidence = await readFile(
		path.join(h.options.reportBase, result.invocation, row.evidence.path),
	);
	assert.equal(sha256(evidence), row.evidence.sha256);
	const aggregate = await readFile(
		path.join(h.options.reportBase, result.invocation, 'lifecycle-aggregate.json'),
	);
	assert.ok(aggregate.length <= LIMITS.report);
});
test('smoke includes all ten native variants, including manual cases; negatives retain scratch and are not graceful', async (t) => {
	const h = await harness(t, { args: ['--lifecycle=smoke'] });
	const result = await runLifecycle(h.options);
	assert.equal(result.ok, true);
	assert.equal(result.qualification, false);
	assert.equal(h.calls.length, 10);
	for (const id of ['l02-lost-reply', 'l04-hidden', 'l04-other-application']) {
		assert.ok(
			result.unrunRequiredVariants.includes(id),
			`${id} must remain required outside smoke`,
		);
	}
	assert.deepEqual(
		result.runs.map((row) => row.id),
		smoke.map((row) => row.id),
	);
	for (const row of result.runs) {
		assert.equal(row.supervisor.processTreeCleaned, true);
		assert.equal(row.scratchRetained, row.expectedDisposition === 'expected-incomplete');
		assert.equal(row.gracefulCleanupComplete, row.expectedDisposition === 'graceful');
		assert.equal(row.supervisor.expectedCode, row.expectedDisposition === 'graceful' ? 0 : 2);
	}
});
test('full matrix never launches unimplemented variants and is nonzero not-run', async (t) => {
	const h = await harness(t, { args: ['--lifecycle=all'] });
	const result = await runLifecycle(h.options);
	assert.equal(result.ok, false);
	assert.equal(result.status, 'not-run');
	assert.equal(result.exitCode, 1);
	assert.equal(result.runs.length, 47);
	assert.equal(h.calls.length, 13);
	assert.equal(result.runs.filter((row) => row.status === 'not-run').length, 34);
	assert.equal(result.unrunRequiredVariants.length, 34);
	assert.deepEqual(
		h.calls.map((call) => call.args[1]),
		implemented.map((row) => row.id),
	);
});
test('specific planned and platform-inapplicable variants do not build or launch', async (t) => {
	for (const [id, platform] of [
		['l06-old-incarnation-replay', 'darwin'],
		['l10-dock-quit', 'linux'],
	]) {
		const h = await harness(t, { args: [`--lifecycle=${id}`], platform });
		const result = await runLifecycle(h.options);
		assert.equal(result.status, 'not-run');
		assert.equal(result.ok, false);
		assert.equal(h.calls.length, 0);
		assert.equal(h.builds(), 0);
	}
});
test('unknown and mixed selectors are rejected before artifact preparation', async (t) => {
	const h = await harness(t, { args: ['--lifecycle=unknown'] });
	await assert.rejects(runLifecycle(h.options), /Unknown/);
	assert.equal(h.builds(), 0);
});
test('unavailable preflight is nonzero and never converted to a successful skip', async (t) => {
	const h = await harness(t, {
		prepareArtifacts: async () => {
			throw new EnvironmentUnavailable('desktop unavailable');
		},
	});
	const result = await runLifecycle(h.options);
	assert.equal(result.status, 'unavailable');
	assert.equal(result.ok, false);
	assert.equal(result.exitCode, 1);
	assert.equal(result.runs[0].status, 'not-run');
	assert.equal(h.calls.length, 0);
});
test('supervision rejection retains scratch and partial report, stops later processes and never grants exit proof', async (t) => {
	const h = await harness(t, { args: ['--lifecycle=smoke'] });
	const execute = h.options.execute;
	h.options.execute = async (...args) => {
		await execute(...args);
		throw new Error('process-tree cleanup failed');
	};
	const result = await runLifecycle(h.options);
	assert.equal(result.status, 'failed');
	assert.equal(h.calls.length, 1);
	assert.equal(result.runs[0].scratchRetained, true);
	assert.equal(result.runs[0].supervisor.processTreeCleaned, false);
	assert.equal(result.runs[0].supervisor.expectedCodeVerified, false);
	assert.ok(result.runs[0].evidence);
	await verifyLifecycleOwnership(h.calls[0].args[3], h.calls[0].args[5]);
	assert.equal(
		result.runs.slice(1).every((row) => row.status === 'not-run'),
		true,
	);
});
test('native stdout and exclusive file must match byte for byte; failure keeps scratch', async (t) => {
	const h = await harness(t);
	const execute = h.options.execute;
	h.options.execute = async (...args) => `${(await execute(...args)).trim()} `;
	const result = await runLifecycle(h.options);
	assert.equal(result.status, 'failed');
	assert.match(result.runs[0].error, /differs/);
	assert.equal(result.runs[0].scratchRetained, true);
});
test('a stale binary/source pair cannot satisfy expected hashes or trigger deletion', async (t) => {
	const h = await harness(t);
	h.prepared.expectedHashes = { ...HASHES, nativeSourceSha256: '9'.repeat(64) };
	const result = await runLifecycle(h.options);
	assert.equal(result.status, 'failed');
	assert.match(result.runs[0].error, /fingerprint/);
	assert.equal(result.runs[0].scratchRetained, true);
});
test('changing executable or source after preparation fails before launching', async (t) => {
	for (const sources of [false, true]) {
		const h = await harness(t);
		if (sources) {
			h.prepared.verifySources = async () => ({ ...HASHES, frontendSourceSha256: '9'.repeat(64) });
		} else {
			h.options.prepareArtifacts = async () => {
				await writeFile(h.prepared.executable, 'changed');
				return h.prepared;
			};
		}
		const result = await runLifecycle(h.options);
		assert.equal(result.status, 'failed');
		assert.equal(h.calls.length, 0);
	}
});
test('remaining aggregate budget bounds execute timeout and an overrun cannot pass', async (t) => {
	let clock = 0;
	const h = await harness(t, { now: () => clock });
	h.prepared.verifySources = async () => {
		clock = LIMITS.aggregate - 500;
		return HASHES;
	};
	const execute = h.options.execute;
	h.options.execute = async (...args) => {
		const output = await execute(...args);
		clock += 501;
		return output;
	};
	const result = await runLifecycle(h.options);
	assert.equal(h.calls[0].options.timeout, 500);
	assert.equal(result.status, 'failed');
	assert.equal(result.runs[0].scratchRetained, true);
	assert.equal(result.runs[0].supervisor.deadlineExceeded, true);
});
test('expired aggregate budget stops before launching even after source verification', async (t) => {
	let clock = 0;
	const h = await harness(t, { now: () => clock });
	h.prepared.verifySources = async () => {
		clock = LIMITS.aggregate;
		return HASHES;
	};
	const result = await runLifecycle(h.options);
	assert.equal(result.status, 'failed');
	assert.equal(h.calls.length, 0);
});
test('aggregate overflow yields a bounded failed index, never PASS or truncated gates', async (t) => {
	const h = await harness(t);
	h.prepared.metadata.oversized = 'x'.repeat(LIMITS.report);
	const result = await runLifecycle(h.options);
	assert.equal(result.status, 'failed');
	assert.equal(result.exitCode, 1);
	assert.equal(result.metadata, null);
	assert.deepEqual(result.gates, GATES);
	assert.ok(Buffer.byteLength(encodeLifecycleAggregate(result)) <= LIMITS.report);
});
test('ownership marker tampering after native exit prevents scratch deletion', async (t) => {
	const h = await harness(t);
	const execute = h.options.execute;
	h.options.execute = async (command, args, options) => {
		const output = await execute(command, args, options);
		await writeFile(
			path.join(args[3], OWNER_MARKER),
			JSON.stringify({ schema: 1, runId: '0'.repeat(32) }),
		);
		return output;
	};
	const result = await runLifecycle(h.options);
	assert.equal(result.status, 'failed');
	assert.match(result.runs[0].error, /marker mismatch/);
	assert.ok((await lstat(h.calls[0].args[3])).isDirectory());
});
test('cleanup guards reject noncanonical paths, foreign/duplicate markers and symlinked evidence', async (t) => {
	const h = await harness(t);
	const parent = await realpath(h.options.scratchBase);
	const marker = path.join(parent, OWNER_MARKER);
	await writeFile(marker, JSON.stringify({ schema: 1, runId: RUN }));
	await verifyLifecycleOwnership(parent, RUN);
	await assert.rejects(removeLifecycleScratch(`${parent}/.`, RUN), /canonical/);
	await assert.rejects(removeLifecycleScratch(parent, '2'.repeat(32)), /mismatch/);
	await writeFile(marker, `{"schema":1,"runId":"${RUN}","runId":"${RUN}"}`);
	await assert.rejects(removeLifecycleScratch(parent, RUN), /Duplicate/);
	await rm(marker);
	const target = path.join(h.base, 'marker-target');
	await writeFile(target, JSON.stringify({ schema: 1, runId: RUN }));
	try {
		await symlink(target, marker);
	} catch (error) {
		if (process.platform === 'win32' && ['EPERM', 'EACCES'].includes(error.code)) {
			t.diagnostic('Windows symlink permission unavailable; other deletion guards verified');
			return;
		}
		throw error;
	}
	await assert.rejects(removeLifecycleScratch(parent, RUN), /Unsafe/);
	await assert.rejects(readBoundedFile(marker), /Unsafe/);
	assert.ok((await lstat(parent)).isDirectory());
	assert.equal(await readFile(target, 'utf8'), JSON.stringify({ schema: 1, runId: RUN }));
});
test('bounded file reads reject oversized reports', async (t) => {
	const h = await harness(t);
	const filename = path.join(h.base, 'oversized.json');
	await writeFile(filename, 'x'.repeat(LIMITS.report + 1));
	await assert.rejects(readBoundedFile(filename), /oversized/);
});
test('source fingerprint matches build.rs big-endian length/path/bytes protocol independently', async (t) => {
	const h = await harness(t);
	await mkdir(path.join(h.base, 'inputs'));
	await writeFile(path.join(h.base, 'inputs/a'), 'alpha');
	await writeFile(path.join(h.base, 'inputs/b'), 'β');
	const digest = createHash('sha256');
	for (const [name, value] of [
		[`inputs${path.sep}a`, 'alpha'],
		[`inputs${path.sep}b`, 'β'],
	]) {
		for (const bytes of [Buffer.from(name), Buffer.from(value)]) {
			const length = Buffer.alloc(8);
			length.writeBigUInt64BE(BigInt(bytes.length));
			digest.update(length);
			digest.update(bytes);
		}
	}
	assert.equal(await fingerprintSources(h.base, ['inputs']), digest.digest('hex'));
});
test('source fingerprint sorting follows Rust path components, not raw string order', async (t) => {
	const h = await harness(t);
	await mkdir(path.join(h.base, 'src'));
	await mkdir(path.join(h.base, 'src-tauri'));
	await writeFile(path.join(h.base, 'src/a'), 'frontend');
	await writeFile(path.join(h.base, 'src-tauri/b'), 'native');
	const digest = createHash('sha256');
	for (const [name, contents] of [
		[`src${path.sep}a`, 'frontend'],
		[`src-tauri${path.sep}b`, 'native'],
	]) {
		for (const bytes of [Buffer.from(name), Buffer.from(contents)]) {
			const length = Buffer.alloc(8);
			length.writeBigUInt64BE(BigInt(bytes.length));
			digest.update(length);
			digest.update(bytes);
		}
	}
	assert.equal(await fingerprintSources(h.base, ['src-tauri', 'src']), digest.digest('hex'));
});

test('hash-root extraction reads actual build.rs and requires the lifecycle additions without modifying native files', async (t) => {
	const h = await harness(t);
	await mkdir(path.join(h.base, 'src-tauri'));
	await writeFile(
		path.join(h.base, 'src-tauri/build.rs'),
		'fingerprint("FIXTURE_NATIVE_SHA256", &["src"]); fingerprint("FIXTURE_FRONTEND_SHA256", &["../dist"]);',
	);
	await assert.rejects(
		calculateLifecycleSourceHashes(h.base),
		/Lifecycle fingerprint input missing/,
	);
});
test('setup and armed bounds are independently checked in native trace', () => {
	for (const mutate of [
		(r) => {
			entry(r, 'workspace-ready').elapsedMs = '30001';
		},
		(r) => {
			r.trace.at(-1).elapsedMs = '120006';
		},
		(r) => {
			entry(r, 'workspace-ready').document = STATUS;
		},
		(r) => {
			entry(r, 'creation-reserved').origin = 'application-report';
		},
		(r) => {
			entry(r, 'native-sentinel-started').origin = 'application-report';
		},
		(r) => {
			entry(r, 'destroy-requested').origin = 'application-report';
		},
	]) {
		const report = fixture();
		mutate(report);
		assert.throws(() => validate(report));
	}
});
test('manual close cannot be replaced with a frontend programmatic stimulus', () => {
	const report = fixture('l01-window-control');
	const earlyRequest = { ...entry(report, 'workspace-ready'), kind: 'programmatic-close-request' };
	const trace = [...report.trace];
	const veto = trace.indexOf(entry(report, 'close-veto'));
	trace.splice(veto, 0, earlyRequest);
	rewriteTrace(report, trace);
	assert.throws(() => validate(report), /Manual close/);
});
test('missing independent source hashes prevent process launch', async (t) => {
	const h = await harness(t);
	h.prepared.expectedHashes = { ...HASHES, nativeSourceSha256: null };
	const result = await runLifecycle(h.options);
	assert.equal(result.status, 'failed');
	assert.equal(h.calls.length, 0);
});
test('unsupported platforms are explicitly unavailable, not successful skips', async (t) => {
	const h = await harness(t, { platform: 'freebsd' });
	const result = await runLifecycle(h.options);
	assert.equal(result.status, 'unavailable');
	assert.equal(result.exitCode, 1);
	assert.equal(h.calls.length, 0);
});

async function artifactFixture(t) {
	const h = await harness(t);
	const repository = path.join(h.base, 'repository');
	const root = path.join(repository, 'prototypes/application-integration');
	const base = path.join(root, 'src-tauri');
	const roots = [
		'src',
		'build.rs',
		'../../../src-tauri/src/plugin_management/primitives.rs',
		'../../../src-tauri/src/plugin_management/lifecycle',
		'../lifecycle-cases.json',
	];
	await mkdir(path.join(base, 'src'), { recursive: true });
	await mkdir(path.join(repository, 'src-tauri/src/plugin_management/lifecycle'), {
		recursive: true,
	});
	await mkdir(path.join(root, 'dist'));
	await writeFile(path.join(root, 'dist/index.html'), 'portable synthetic frontend');
	await writeFile(path.join(base, 'src/module.rs'), 'portable synthetic source');
	await writeFile(
		path.join(repository, 'src-tauri/src/plugin_management/primitives.rs'),
		'portable synthetic primitives',
	);
	await writeFile(
		path.join(repository, 'src-tauri/src/plugin_management/lifecycle/mod.rs'),
		'portable synthetic lifecycle',
	);
	await writeFile(path.join(root, 'lifecycle-cases.json'), JSON.stringify(CATALOG));
	await writeFile(
		path.join(base, 'build.rs'),
		`fingerprint("FIXTURE_NATIVE_SHA256", &[${roots.map((item) => JSON.stringify(item)).join(',')}]); fingerprint("FIXTURE_FRONTEND_SHA256", &["../dist"]);`,
	);
	await writeFile(
		path.join(base, 'Cargo.lock'),
		'[[package]]\nname = "tauri"\nversion = "0.0.0-portable-test"\n[[package]]\nname = "wry"\nversion = "0.0.0-portable-test"\n',
	);
	const artifacts = path.join(h.base, 'artifacts');
	const reports = path.join(h.base, 'build-reports');
	await mkdir(artifacts);
	await mkdir(reports);
	const bundleDirectory = path.join(artifacts, 'deb');
	await mkdir(bundleDirectory);
	await writeFile(
		path.join(bundleDirectory, 'portable-test.deb'),
		'synthetic package; never extracted',
	);
	const calls = [];
	let launcherPrepared = false;
	const options = {
		root,
		artifacts,
		reports,
		platform: 'darwin',
		env: {},
		tools: {
			nodeMajor: 26,
			platformPlan: () => ({
				artifactKind: 'portable-test-only',
				bundleDirectory,
				appDir: path.join(artifacts, 'AppDir'),
				buildArgs: ['exec', 'tauri', 'build'],
				executable: h.prepared.executable,
			}),
			findTool: async (name) => `/synthetic/${name}`,
			pnpmInvocation: async () => ({
				command: '/synthetic/pnpm',
				prefix: [],
				cli: h.prepared.executable,
			}),
		},
		prepareLauncher: async (directory) => {
			assert.equal(directory, artifacts);
			launcherPrepared = true;
			const executable = path.join(directory, 'process_launcher.exe');
			await writeFile(executable, 'synthetic launcher; never executed');
			return { executable, sha256: sha256(await readFile(executable)) };
		},
		execute: async (command, args, executionOptions) => {
			if (options.platform === 'win32') {
				assert.equal(
					launcherPrepared,
					true,
					'launcher must be installed in parent before any execute',
				);
			}
			calls.push({ command, args, options: executionOptions });
			assert.equal(executionOptions.env.CARGO_NET_OFFLINE, 'true');
			if (args.includes('-Command') || command.endsWith('/environment_probe')) {
				return JSON.stringify({
					available: true,
					reason: null,
					details: { syntheticPortableProbe: true },
				});
			}
			if (args.includes('rev-parse')) {
				return 'a'.repeat(40);
			}
			if (args.includes('status')) {
				return ' M synthetic-input\n';
			}
			return 'synthetic portable version output';
		},
	};
	return { options, calls, base, roots };
}
test('artifact factory uses platform helpers, offline builds, launcher preparation and independent fingerprints without executing an app', async (t) => {
	for (const platform of ['darwin', 'win32', 'linux']) {
		const h = await artifactFixture(t);
		h.options.platform = platform;
		const prepared = await prepareLifecycleArtifacts(h.options);
		assert.equal(prepared.metadata.engineVersion, null);
		assert.equal(prepared.metadata.commit, 'a'.repeat(40));
		assert.equal(prepared.metadata.dirty, true);
		assert.equal(
			prepared.expectedHashes.nativeSourceSha256,
			await fingerprintSources(h.base, h.roots),
		);
		assert.equal(
			prepared.expectedHashes.frontendSourceSha256,
			await fingerprintSources(h.base, ['../dist']),
		);
		assert.equal(prepared.metadata.dependencies.length, 2);
		const applicationBuild = h.calls.find((call) => call.args.includes('tauri'));
		assert.deepEqual(applicationBuild.args, [
			'exec',
			'tauri',
			'build',
			'--',
			'--bin',
			'application-integration-fixture',
		]);
		assert.equal(
			h.calls.some(
				(call) => call.args.includes('seed') || call.args.includes('--lifecycle-variant'),
			),
			false,
		);
		assert.ok(h.calls.every((call) => call.command !== prepared.executable));
		if (platform === 'win32') {
			assert.match(prepared.metadata.launcherSha256, /^[a-f0-9]{64}$/);
		} else if (platform === 'linux') {
			assert.ok(h.calls.some((call) => call.args.includes('environment_probe')));
		}
	}
});
test('artifact factory negative preflight stops before packaged build and preserves unavailable classification', async (t) => {
	const h = await artifactFixture(t);
	h.options.platform = 'linux';
	const execute = h.options.execute;
	h.options.execute = async (command, args, options) => {
		if (command.endsWith('/environment_probe')) {
			return JSON.stringify({ available: false, reason: 'desktop-unavailable', details: {} });
		}
		return execute(command, args, options);
	};
	await assert.rejects(prepareLifecycleArtifacts(h.options), EnvironmentUnavailable);
	assert.equal(
		h.calls.some((call) => call.args.includes('tauri')),
		false,
	);
});
test('Windows artifact preparation refuses absent parent launcher before tool execution', async (t) => {
	const h = await artifactFixture(t);
	h.options.platform = 'win32';
	delete h.options.prepareLauncher;
	await assert.rejects(prepareLifecycleArtifacts(h.options), /parent-owned launcher/);
	assert.equal(h.calls.length, 0);
});

test('module has no runner import cycle and default factory never builds or executes seed', async () => {
	const source = await readFile(new URL('./lifecycle-runner.mjs', import.meta.url), 'utf8');
	assert.doesNotMatch(source, /(?:from\s*|import\s*\()\s*['"]\.\/run\.mjs/);
	assert.doesNotMatch(
		prepareLifecycleArtifacts.toString(),
		/['"]seed['"]|seedExecutable|seed-build/,
	);
	assert.equal(
		path.resolve(FIXTURE_ROOT),
		path.resolve(fileURLToPath(new URL('./', import.meta.url))),
	);
});
