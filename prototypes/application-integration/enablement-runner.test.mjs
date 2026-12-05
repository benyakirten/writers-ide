import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { cp, mkdir, mkdtemp, readFile, readdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import {
	enablementSelector,
	parseEnablementReport,
	enablementStages,
	validateEnablementFaultProgress,
} from './run.mjs';
import { EnablementOwner } from './frontend/enablement-owner.mjs';
import { counter, decode, TRUSTED_CATALOG_ID } from './frontend/enablement-wire.mjs';

test('Git CRLF checkout preserves exact enablement package bytes', async () => {
	const scratch = await mkdtemp(join(tmpdir(), 'enablement-package-checkout-'));
	const root = fileURLToPath(new URL('../../', import.meta.url));
	const relative = 'prototypes/application-integration/enablement-packages';
	const destination = join(scratch, relative);
	function git(...args) {
		return execFileSync('git', ['--no-pager', '-c', 'core.autocrlf=true', ...args], {
			cwd: scratch,
			timeout: 10000,
			stdio: 'pipe',
		});
	}
	try {
		await mkdir(join(scratch, 'prototypes/application-integration'), { recursive: true });
		await cp(join(root, relative), destination, { recursive: true });
		await cp(join(root, '.gitattributes'), join(scratch, '.gitattributes'));
		git('init');
		// Only the owned temporary repository receives index writes.
		git('add', '--', '.gitattributes', relative);
		await rm(destination, { recursive: true });
		git('checkout-index', '--all', '--force');
		const files = await readdir(join(root, relative, 'fixture'), {
			recursive: true,
			withFileTypes: true,
		});
		for (const file of files) {
			if (!file.isFile()) {
				continue;
			}
			const source = join(file.parentPath, file.name);
			const target = source.replace(join(root, relative), destination);
			assert.deepEqual(await readFile(target), await readFile(source), file.name);
		}
	} finally {
		await rm(scratch, { recursive: true, force: true });
	}
});

const runId = 'a'.repeat(32);
const output = (value) => `APPLICATION_INTEGRATION_RESULT ${JSON.stringify(value)}\n`;
test('exclusive enablement selectors preserve the no-argument legacy selection', () => {
	assert.equal(enablementSelector([]), null);
	assert.equal(enablementSelector(['--enablement=normal']), 'normal');
	assert.equal(enablementSelector(['--enablement=faults']), 'faults');
	for (const args of [
		['--enablement=normal', '--enablement=faults'],
		['--enablement=normal', '--shutdown-scenario', 'slow'],
		['--enablement=unknown'],
		['--enablement', 'normal'],
	]) {
		assert.throws(() => enablementSelector(args));
	}
});
test('enablement never accepts legacy PASS, wrong invocation, partial/fake stages or oversized reports', () => {
	for (const scenario of ['normal', 'faults']) {
		const incomplete = {
			version: 1,
			campaign: 'enablement',
			scenario,
			runId,
			ok: true,
			cleanupComplete: true,
			catalogId: TRUSTED_CATALOG_ID,
			verifiedExecutableDelivery: false,
			trustedStaticCallbacks: true,
			stages: [],
		};
		for (const value of [
			{
				ok: true,
				cleanupComplete: true,
				runId,
				stages: enablementStages[scenario].map((name) => ({ name, ok: true })),
			},
			{ ...incomplete, runId: 'b'.repeat(32) },
			{ ...incomplete, scenario: 'legacy' },
			{ ...incomplete, ok: false, error: 'required-campaign-stages-not-implemented' },
			incomplete,
			{ ...incomplete, stages: enablementStages[scenario].map((name) => ({ name, ok: true })) },
			{
				...incomplete,
				stages: enablementStages[scenario].map((name) => ({
					name,
					ok: true,
					evidence: { fabricated: true },
				})),
				observations: ['manager', 'workspace-a', 'workspace-b', 'probe'].map((document) => ({
					document,
					cases: [{ name: 'fake', ok: true }],
				})),
			},
			{ ...incomplete, padding: 'é'.repeat(600000) },
		]) {
			assert.throws(() => parseEnablementReport(output(value), runId, scenario));
		}
		assert.throws(() =>
			parseEnablementReport(output(incomplete) + output(incomplete), runId, scenario),
		);
	}
});
test('native counters never pass through JavaScript Number; receiving length is encoded UTF-8', () => {
	assert.equal(counter('9223372036854775807'), 9223372036854775807n);
	for (const value of ['01', '-1', '1e2', '9223372036854775808', 1]) {
		assert.throws(() => counter(value));
	}
	assert.throws(() => decode('{"value":"éé"}', 14));
});

function faultProgressFixture() {
	const service = 'c'.repeat(32);
	const source = { service, revision: '1', providerChoice: true };
	function owner(document, projects) {
		const openings = projects.map((project, index) => ({
			ticket: `${document}-ticket-${index}`,
			opening: `${document}-opening-${index}`,
			project,
		}));
		const instances = [];
		function row(componentId, project = null, opening = null) {
			return {
				packageId: '@enablement/fixture',
				componentId,
				windowId: document,
				projectId: project,
				openingId: opening,
				status: 'inactive',
				activationId: null,
				history: { setup: 'not-run', blocked: false },
				unavailableRequiredPublications: [],
			};
		}
		for (const component of ['provider', 'styles', 'profile']) {
			instances.push(row(component));
		}
		for (const opening of openings) {
			for (const component of ['required', 'optional', 'editor', 'unreviewed', 'native']) {
				instances.push(row(component, opening.project, opening.opening));
			}
		}
		return {
			document,
			attempts: {},
			eventFailure: null,
			observation: {
				catalog: TRUSTED_CATALOG_ID,
				source: '0',
				revision: '1',
				generation: '1',
				highwater: '0',
				entered: false,
				recorderHealthy: true,
				planningCurrent: true,
				openings,
				instances,
			},
		};
	}
	const owners = [
		owner('workspace-a', ['project-1', 'project-2']),
		owner('workspace-b', ['project-1']),
	];
	const expired = { ok: false, error: { code: 'result-expired' } };
	const stages = [
		{
			name: 'receipt-expiry',
			ok: true,
			evidence: {
				original: { action: 'a'.repeat(32), sequence: '1', terminal: true },
				aged: { action: 'a'.repeat(32), sequence: '1', expiredBy: 'native-receipt-age' },
				query: expired,
				duplicate: expired,
				before: source,
				after: source,
				beforeOwners: owners,
				afterOwners: owners,
			},
		},
		{
			name: 'full-budgets',
			ok: true,
			evidence: {
				reservation: {
					totalCap: 32 * 1024 * 1024,
					ordinaryCap: 32 * 1024 * 1024 - 320 * 1024,
					retainedBefore: 1024,
					reserved: 32 * 1024 * 1024 - 320 * 1024 - 1024,
				},
				refusal: { ok: false, error: { code: 'encoded-budget' } },
				renewal: { valid: true, service },
				before: source,
				after: source,
				nextSequenceBefore: '2',
				nextSequenceAfter: '2',
			},
		},
	];
	for (const name of [
		'participant-close-before-cutoff',
		'participant-close-after-cutoff',
		'manager-destroyed-after-admission',
	]) {
		const before = name === 'participant-close-before-cutoff';
		const manager = name === 'manager-destroyed-after-admission';
		const point = before ? 'before-admission' : 'after-admission';
		const action = 'b'.repeat(32);
		const review = 'd'.repeat(32);
		const receipt = {
			action,
			sequence: '2',
			terminal: true,
			admission: before ? 'not-admitted' : 'admitted',
			operation: { review },
			durable: { kind: before ? 'not-admitted' : 'saved' },
			runtime: { members: { 'workspace-b': { kind: 'departed' } } },
		};
		stages.push({
			name,
			ok: true,
			evidence: {
				closedDocument: manager ? 'manager' : 'workspace-b',
				closedSession: '5'.repeat(32),
				replacementSession: '6'.repeat(32),
				review,
				confirmation: { review, sequence: '2', consent: true },
				gate: { point, action, released: false, finished: false, forcedRelease: false },
				finishedGate: { point, action, released: true, finished: true, forcedRelease: false },
				heldReceipt: {
					...receipt,
					terminal: false,
					admission: before ? 'preparing' : 'admitted',
					durable: { kind: 'pending' },
				},
				receipt,
				before: source,
				after: before ? source : { service, revision: '2', providerChoice: manager },
				membersAfterClose: manager
					? [{ document: 'workspace-a' }, { document: 'workspace-b' }]
					: [{ document: 'workspace-a' }],
				oldReviewRefusal: manager ? { ok: false, error: { code: 'stale-review' } } : null,
			},
		});
	}
	return JSON.parse(JSON.stringify({ stages }));
}

test('native cutoff/expiry/budget evidence is checked without qualifying an incomplete campaign', () => {
	validateEnablementFaultProgress(faultProgressFixture());
	const mutations = [
		(report) => {
			report.stages[0].evidence.query.ok = true;
		},
		(report) => {
			report.stages[0].evidence.after.revision = '2';
		},
		(report) => {
			report.stages[0].evidence.afterOwners[0].attempts.provider = 1;
		},
		(report) => {
			report.stages[1].evidence.reservation.reserved--;
		},
		(report) => {
			report.stages[1].evidence.renewal.valid = false;
		},
		(report) => {
			report.stages[1].evidence.nextSequenceAfter = '3';
		},
		(report) => {
			report.stages[2].evidence.receipt.admission = 'admitted';
		},
		(report) => {
			report.stages[3].evidence.gate.forcedRelease = true;
		},
		(report) => {
			report.stages[3].evidence.after.revision = '1';
		},
		(report) => {
			report.stages[3].evidence.receipt.runtime.members['workspace-b'].kind = 'reported';
		},
		(report) => {
			report.stages[4].evidence.replacementSession = report.stages[4].evidence.closedSession;
		},
		(report) => {
			report.stages[4].evidence.oldReviewRefusal.ok = true;
		},
	];
	for (const mutate of mutations) {
		const report = faultProgressFixture();
		mutate(report);
		assert.throws(() => validateEnablementFaultProgress(report));
	}
	assert.throws(() => parseEnablementReport(output(faultProgressFixture()), runId, 'faults'));
});

function fixture() {
	let time = 0;
	let starts = 0;
	const sent = [];
	const target = {
		packageId: '@enablement/fixture',
		componentId: 'provider',
		projectId: null,
		windowId: 'workspace-a',
		openingId: null,
	};
	const row = {
		component: { ...target, dependencies: [] },
		project: null,
		slotId: 'provider',
		setup: 'not-run',
		blocked: false,
		registered: true,
	};
	let active = false;
	const live = {
		ready: true,
		rows: [row],
		instances: () => [
			{
				...target,
				status: active ? 'active' : 'inactive',
				activationId: active ? 'activation-1' : null,
				unavailableRequiredPublications: [],
				history: { blocked: row.blocked, setup: row.setup },
			},
		],
		bridge: {
			host: {
				setupObservationHealthy: true,
				get: () => ({
					status: active ? 'active' : 'inactive',
					instanceId: active ? 'activation-1' : null,
				}),
				unavailableRequiredPublications: () => [],
				activate() {
					starts++;
					active = true;
					row.setup = 'succeeded';
				},
				deactivate() {
					active = false;
				},
			},
		},
	};
	const owner = new EnablementOwner(
		live,
		async (value) => {
			sent.push(value);
			return {};
		},
		() => time,
	);
	owner.synchronize({
		service: 'service',
		document: 'workspace-a',
		attachment: 'attachment',
		catalogId: TRUSTED_CATALOG_ID,
		source: '0',
		revision: '0',
		base: {
			applications: [
				{ packageId: target.packageId, componentId: target.componentId, choice: 'enabled' },
			],
			overrides: [],
			prerequisites: [
				{
					packageId: target.packageId,
					componentId: target.componentId,
					projectId: null,
					blockers: [],
				},
			],
			retryPolicy: 'automatic',
		},
	});
	owner.lease = 30000;
	const prepare = {
		version: 1,
		kind: 'prepare',
		service: 'service',
		document: 'workspace-a',
		attachment: 'attachment',
		action: 'action-1',
		sequence: '1',
		generation: owner.generation.toString(),
		source: '0',
		revision: '0',
		catalog: TRUSTED_CATALOG_ID,
		targets: [target],
		fenceMs: 5000,
	};
	const apply = {
		...prepare,
		kind: 'apply',
		preparedSource: '0',
		preparedRevision: '0',
		extendsFence: false,
		changes: [],
		policy: null,
		starts: [target],
		stops: [],
		retryAllowances: [],
		instances: [],
	};
	return {
		owner,
		prepare,
		apply,
		sent,
		row,
		get starts() {
			return starts;
		},
		time(value) {
			time = value;
		},
	};
}
test('Prepare has an unextended five-second fence and permanently retires its sequence', async () => {
	const f = fixture();
	await f.owner.prepare(f.prepare);
	f.time(5000);
	await assert.rejects(f.owner.apply(f.apply), /fence/);
	assert.equal(f.starts, 0);
	assert.equal(f.owner.highwater, 1n);
	await assert.rejects(f.owner.prepare({ ...f.prepare, action: 'replacement' }), /sequence/);
});
test('exact duplicate delivery returns its retained report without another setup attempt', async () => {
	const f = fixture();
	await f.owner.prepare(f.prepare);
	await f.owner.apply(f.apply);
	await f.owner.apply(f.apply);
	assert.equal(f.starts, 1);
	assert.equal(f.sent.filter((value) => value.kind === 'applied').length, 2);
	await assert.rejects(
		f.owner.apply({ ...f.apply, changes: [{ invalid: true }] }),
		/payload mismatch/,
	);
});
test('external invalidation suppresses starts and failed setup cannot inherit a Retry allowance', async () => {
	const invalidated = fixture();
	await invalidated.owner.prepare(invalidated.prepare);
	invalidated.owner.changed(true);
	await assert.rejects(invalidated.owner.apply(invalidated.apply));
	assert.equal(invalidated.starts, 0);
	const failed = fixture();
	failed.row.setup = 'failed';
	await failed.owner.prepare(failed.prepare);
	await failed.owner.apply(failed.apply);
	assert.equal(failed.starts, 0);
	assert.equal(failed.sent.at(-1).report.instances[0].outcome, 'blocked');
});
test('synchronization retires a prepared fence even when source values return unchanged', async () => {
	const f = fixture();
	await f.owner.prepare(f.prepare);
	f.owner.synchronize({
		service: f.owner.service,
		document: f.owner.document,
		attachment: f.owner.attachment,
		catalogId: f.owner.catalog,
		source: f.owner.source,
		revision: f.owner.revision,
		base: f.owner.base,
	});
	await assert.rejects(f.owner.apply(f.apply), /fence/);
	assert.equal(f.starts, 0);
	assert.equal(f.owner.highwater, 1n);
});
test('a Retry allowance cannot authorize a different exact instance', async () => {
	const f = fixture();
	f.row.setup = 'failed';
	await f.owner.prepare(f.prepare);
	await f.owner.apply({
		...f.apply,
		retryAllowances: f.apply.starts,
		request: { kind: 'retry', instance: { ...f.apply.starts[0], windowId: 'workspace-b' } },
	});
	assert.equal(f.starts, 0);
	assert.equal(f.sent.at(-1).report.instances[0].outcome, 'blocked');
});
test('Advance-and-apply updates intent once and guards cannot start a now-disabled target', async () => {
	const f = fixture();
	await f.owner.prepare(f.prepare);
	await f.owner.apply({
		...f.apply,
		kind: 'advanceAndApply',
		source: '1',
		revision: '1',
		changes: [
			{
				component: {
					packageId: f.row.component.packageId,
					componentId: f.row.component.componentId,
				},
				projectId: null,
				before: 'enabled',
				after: 'disabled',
			},
		],
	});
	assert.equal(f.owner.source, '1');
	assert.equal(f.owner.base.applications[0].choice, 'disabled');
	assert.equal(f.starts, 0);
	assert.equal(f.owner.record.deadline, 5000);
});
test('lost recorder health after a real callback reports unfinished, not fabricated setup success', async () => {
	const f = fixture();
	const host = f.owner.live.bridge.host;
	const activate = host.activate;
	host.activate = () => {
		activate();
		host.setupObservationHealthy = false;
	};
	await f.owner.prepare(f.prepare);
	await f.owner.apply(f.apply);
	assert.equal(f.starts, 1);
	assert.equal(f.owner.current, false);
	assert.equal(f.sent.at(-1).report.complete, false);
	assert.equal(f.sent.at(-1).report.instances[0].outcome, 'unfinished');
	assert.equal(f.sent.at(-1).report.instances[0].observed, null);
});
test('retire-through requires quiescence and cannot move highwater backwards', async () => {
	const f = fixture();
	f.owner.entered = true;
	assert.throws(() =>
		f.owner.retire({ challenge: 'challenge', expectedHighwater: '0', retiredThrough: '2' }),
	);
	f.owner.entered = false;
	await f.owner.retire({ challenge: 'challenge', expectedHighwater: '0', retiredThrough: '2' });
	assert.equal(f.owner.highwater, 2n);
	await assert.rejects(f.owner.prepare(f.prepare));
	assert.throws(() =>
		f.owner.retire({ challenge: 'challenge-2', expectedHighwater: '2', retiredThrough: '1' }),
	);
});
