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
	validateEnablementFaults,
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
			{ ...incomplete, ok: false, error: 'required-campaign-evidence-incomplete' },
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

// Synthetic wire evidence exercises the runner contract, not native execution or durability.
function fullFaultFixture() {
	let serial = 100;
	const id = () => (serial++).toString(16).padStart(32, '0');
	const clone = (value) => structuredClone(value);
	const refusal = (code) => ({ ok: false, error: { code } });
	const report = {
		version: 1,
		campaign: 'enablement',
		scenario: 'faults',
		runId,
		ok: true,
		cleanupComplete: true,
		catalogId: TRUSTED_CATALOG_ID,
		verifiedExecutableDelivery: false,
		trustedStaticCallbacks: true,
		...faultProgressFixture(),
		errors: [],
		error: null,
	};
	function roles() {
		return ['manager', 'workspace-a', 'workspace-b', 'probe'].map((document) => {
			const role = document.startsWith('workspace-') ? 'workspace' : document;
			const names =
				role === 'manager'
					? ['enablement-manager-native-catalog']
					: ['review', 'confirm', 'resourceSave'].map(
							(kind) => `enablement-${role}-denied-${kind}`,
						);
			if (role === 'workspace') {
				names.push(
					'enablement-workspace-real-host',
					'enablement-workspace-native-openings',
					'enablement-workspace-complete-observation',
				);
			}
			return { document, cases: names.map((name) => ({ name, ok: true })) };
		});
	}
	report.observations = roles();
	const owners = report.stages[0].evidence.beforeOwners;
	const service = 'c'.repeat(32);
	function snapshots(currentService, nativeStatus = null) {
		return clone(owners).map((owner) => {
			const member = nativeStatus?.members.find((row) => row.document === owner.document);
			if (member) {
				owner.observation.openings = member.openings.map(({ ticket, opening, project }) => ({
					ticket,
					opening,
					project,
				}));
				owner.observation.revision = nativeStatus.revision;
			}
			return { ...owner, service: currentService, attachment: member?.attachment ?? id() };
		});
	}
	const target = {
		packageId: '@enablement/fixture',
		componentId: 'provider',
		projectId: null,
		openingId: null,
		windowId: 'workspace-a',
	};
	function review(revision = '1') {
		return {
			kind: 'review',
			review: id(),
			source: '1',
			revision,
			expiresInMs: 60000,
			plan: { instances: [clone(target)], starts: [], stops: [], changes: [] },
		};
	}
	function action(choice = 'enabled', revision = '1', sequence = '1', kind = 'saved') {
		const retained = review(revision);
		const durable =
			kind === 'saved' ? { kind, revision: (BigInt(revision) + 1n).toString() } : { kind };
		return {
			review: retained,
			confirmation: { kind: 'confirm', review: retained.review, sequence, consent: true },
			receipt: {
				action: id(),
				sequence,
				terminal: true,
				admission: 'admitted',
				operation: {
					review: retained.review,
					request: {
						kind: 'application-choice',
						component: { packageId: '@enablement/fixture', componentId: 'provider' },
						choice,
					},
				},
				durable,
				runtime: {
					kind: 'terminal',
					members: {
						'workspace-a': {
							kind: 'reported',
							report: { complete: true, instances: [{ ...target, outcome: 'started' }] },
						},
						'workspace-b': { kind: 'reported', report: { complete: true, instances: [] } },
					},
				},
			},
			durableObserved: { durable: clone(durable) },
		};
	}
	function add(name, evidence) {
		report.stages.push({ name, ok: true, evidence });
	}
	add('unattached-member', {
		nativeStatus: {
			service,
			members: [
				{ document: 'workspace-a', attachment: id() },
				{ document: 'workspace-b', attachment: null },
			],
		},
		refusal: refusal('incomplete-member'),
	});
	add('source-aba', {
		review: review(),
		away: action('disabled', '1', '1'),
		back: action('enabled', '2', '2'),
		refusal: refusal('stale-review'),
	});
	add('live-aba', {
		review: review(),
		transition: snapshots(service)[0],
		refusal: refusal('stale-review'),
	});
	const resource = {
		receipt: {
			action: id(),
			sequence: '3',
			terminal: true,
			admission: 'admitted',
			operation: { kind: 'resourceSave', expectedRevision: '1' },
			durable: { kind: 'saved' },
		},
		before: { revision: '1', settings: {} },
		after: { revision: '1', settings: {} },
	};
	add('resource-noop-invalidation', {
		review: review(),
		write: resource,
		after: { revision: '2' },
		refusal: refusal('stale-review'),
	});
	const duplicate = action();
	duplicate.receipt.operation.request = {
		kind: 'project-choice',
		component: { packageId: '@enablement/fixture', componentId: 'editor' },
		projectId: 'project-1',
		choice: 'inherit',
	};
	add('duplicate-confirmation', { original: duplicate, duplicate: clone(duplicate.receipt) });
	const after = clone(owners);
	for (const owner of after) {
		owner.attempts[`editor:${owner.observation.openings[0].opening}`] = 1;
	}
	add('duplicate-delivery', { action: clone(duplicate), before: clone(owners), after });
	add('late-ack', { response: refusal('stale-application') });
	const expired = action();
	expired.receipt.operation.request = { kind: 'recheck' };
	expired.receipt.admission = 'not-admitted';
	expired.receipt.durable = { kind: 'not-admitted', error: { code: 'prepare-expired' } };
	expired.durableObserved.durable = clone(expired.receipt.durable);
	add('preparation-expiry', { action: expired });
	const failed = action();
	failed.receipt.runtime.members['workspace-a'].report.instances[0].outcome = 'own-setup-failed';
	add('lost-terminal-setup-history', { action: failed, response: refusal('lost-setup-history') });
	add('frozen-member', {
		freeze: {
			denied: true,
			before: { pending: 0 },
			after: { pending: 0 },
			owner: { document: 'workspace-a' },
		},
		nativeStatus: {
			members: [
				{ document: 'workspace-a', available: false },
				{ document: 'workspace-b', available: true },
			],
		},
	});
	const drain = {
		brokerDrained: true,
		settingsDrained: true,
		attachmentSchedulerJoined: true,
		registryClosed: true,
		registryError: null,
		locationOwnerDropped: true,
		ok: true,
	};
	function documents() {
		return ['manager', 'workspace-a', 'workspace-b', 'probe'].map((document) => ({
			document,
			session: id(),
		}));
	}
	function status(currentService, docs, revision) {
		return {
			version: 1,
			service: currentService,
			source: '1',
			revision,
			stopping: false,
			invalid: false,
			cleanupFailed: false,
			members: docs
				.filter((doc) => doc.document.startsWith('workspace-'))
				.map((doc) => ({
					...doc,
					attachment: id(),
					available: true,
					openings: (doc.document === 'workspace-a' ? [1, 2] : [1]).map((project) => ({
						ticket: id(),
						opening: id(),
						project: `project-${project}`,
						state: 'live',
					})),
				})),
		};
	}
	const cases = [];
	const rounds = [];
	let oldDocs = documents();
	let oldStatus = status(service, oldDocs, '1');
	for (let index = 0; index < 3; index++) {
		const freshService = id();
		const freshDocs = documents();
		const revision = index === 2 ? '2' : '1';
		const freshStatus = status(freshService, freshDocs, revision);
		const current = { service: freshService, revision, providerChoice: index !== 2 };
		const beforeReplay = snapshots(freshService, freshStatus);
		const round = {
			phase: ['after-stale-member', 'after-transaction', 'after-completion'][index],
			ok: true,
			historicalOutcomeResolved: false,
			oldStatus: clone(oldStatus),
			drain: clone(drain),
			replacement: {
				oldDocuments: clone(oldDocs),
				drain: clone(drain),
				destruction: { nativeDestroyed: true, documents: clone(oldDocs) },
				freshDocuments: freshDocs,
				freshObservations: roles(),
			},
			freshStatus: clone(freshStatus),
			freshCurrent: {
				version: 1,
				service: freshService,
				catalogId: TRUSTED_CATALOG_ID,
				revision,
				nextActionSequence: '1',
				base: { source: { revision } },
			},
			recoveredCurrent: clone(current),
			afterReplayCurrent: clone(current),
			beforeReplayOwners: beforeReplay,
			afterReplayOwners: clone(beforeReplay),
			staleService: refusal('stale-service'),
			staleDocument: refusal('denied'),
			oldResult: refusal('stale-service'),
		};
		rounds.push(round);
		if (index < 2) {
			const name = ['transaction', 'completion'][index];
			const result = action('disabled', revision, '1', `${name}-outcome-unknown`);
			for (const member of Object.values(result.receipt.runtime.members)) {
				member.kind = 'unfinished';
				delete member.report;
			}
			const beforeOwners = snapshots(freshService, freshStatus);
			oldStatus = clone(freshStatus);
			oldStatus.invalid = true;
			cases.push({
				case: name,
				ok: true,
				before: clone(current),
				beforeOwners,
				afterOwners: clone(beforeOwners),
				requestedChoice: 'disabled',
				review: clone(result.review),
				result,
				query: clone(result.receipt),
				duplicate: clone(result.receipt),
				fault: { fault: name, armed: true, admitted: true, action: result.receipt.action },
				newReview: refusal('unavailable'),
				status: clone(oldStatus),
			});
		} else {
			round.freshAction = action('enabled', revision);
		}
		oldDocs = freshDocs;
	}
	add('transaction-completion-uncertainty', { cases });
	add('shutdown-service-replacement', { rounds });
	add('awaited-broker-settings-registry-cleanup', { ...drain, allRoundsClean: true });
	return clone(report);
}

test('full structurally validated native fault evidence permits aggregate PASS', () => {
	const report = fullFaultFixture();
	assert.equal(report.stages.length, 18);
	assert.equal(validateEnablementFaults(report), undefined);
	assert.deepEqual(parseEnablementReport(output(report), runId, 'faults'), report);
});

test('independent evidence ordering does not change exact identity validation', () => {
	const report = fullFaultFixture();
	report.stages.reverse();
	report.observations.reverse();
	const rounds = report.stages.find((stage) => stage.name === 'shutdown-service-replacement')
		.evidence.rounds;
	for (const round of rounds) {
		for (const rows of [round.beforeReplayOwners, round.afterReplayOwners]) {
			rows.reverse();
			for (const owner of rows) {
				owner.observation.openings.reverse();
			}
		}
	}
	assert.deepEqual(parseEnablementReport(output(report), runId, 'faults'), report);
});

test('full stage labels and manufactured passing booleans are not structural evidence', () => {
	const report = fullFaultFixture();
	for (const stage of report.stages) {
		stage.evidence = { ok: true, fabricated: true };
	}
	assert.throws(
		() => parseEnablementReport(output(report), runId, 'faults'),
		/Invalid enablement evidence/,
	);
});

test('aggregate faults reject adversarial substitutions in every evidence group', async (t) => {
	const stage = (report, name) => report.stages.find((row) => row.name === name).evidence;
	const uncertainty = (report, index = 0) =>
		stage(report, 'transaction-completion-uncertainty').cases[index];
	const replacement = (report, index = 0) =>
		stage(report, 'shutdown-service-replacement').rounds[index];
	const mutations = [
		[
			'retained native errors hidden by PASS',
			(r) => {
				r.errors.push('failed');
			},
		],
		[
			'transaction wrong tag across all retained copies',
			(r) => {
				const p = uncertainty(r);
				for (const receipt of [p.result.receipt, p.query, p.duplicate]) {
					receipt.durable.kind = 'completion-outcome-unknown';
				}
				p.result.durableObserved.durable.kind = 'completion-outcome-unknown';
			},
		],
		[
			'completion wrong tag across all retained copies',
			(r) => {
				const p = uncertainty(r, 1);
				for (const receipt of [p.result.receipt, p.query, p.duplicate]) {
					receipt.durable.kind = 'transaction-outcome-unknown';
				}
				p.result.durableObserved.durable.kind = 'transaction-outcome-unknown';
			},
		],
		[
			'replay snapshot wrong attachment',
			(r) => {
				replacement(r).beforeReplayOwners[0].attachment = 'f'.repeat(32);
			},
		],
		[
			'replay snapshot wrong opening',
			(r) => {
				replacement(r).beforeReplayOwners[0].observation.openings[0].ticket = 'f'.repeat(32);
			},
		],
		[
			'legacy transaction stage',
			(r) => {
				r.stages.find((s) => s.name === 'transaction-completion-uncertainty').name =
					'transaction-uncertainty';
			},
		],
		[
			'legacy replacement stage',
			(r) => {
				r.stages.find((s) => s.name === 'shutdown-service-replacement').name =
					'shutdown-replacement';
			},
		],
		[
			'missing stage',
			(r) => {
				r.stages.pop();
			},
		],
		[
			'duplicate stage',
			(r) => {
				r.stages[1] = structuredClone(r.stages[0]);
			},
		],
		[
			'meaningless role checks',
			(r) => {
				r.observations[0].cases = [{ name: 'fake', ok: true }];
			},
		],
		[
			'unattached wrong refusal',
			(r) => {
				stage(r, 'unattached-member').refusal.error.code = 'unavailable';
			},
		],
		[
			'unattached invented member',
			(r) => {
				stage(r, 'unattached-member').nativeStatus.members[1].document = 'probe';
			},
		],
		[
			'source ABA same write',
			(r) => {
				stage(r, 'source-aba').back = structuredClone(stage(r, 'source-aba').away);
			},
		],
		[
			'live ABA no observation',
			(r) => {
				delete stage(r, 'live-aba').transition.observation;
			},
		],
		[
			'resource no-op revision changed',
			(r) => {
				stage(r, 'resource-noop-invalidation').write.after.revision = '2';
			},
		],
		[
			'resource stale expected revision',
			(r) => {
				stage(r, 'resource-noop-invalidation').write.receipt.operation.expectedRevision = '0';
			},
		],
		[
			'duplicate changed terminal receipt',
			(r) => {
				stage(r, 'duplicate-confirmation').duplicate.sequence = '2';
			},
		],
		[
			'duplicate setup replay',
			(r) => {
				const owner = stage(r, 'duplicate-delivery').after[0];
				owner.attempts[`editor:${owner.observation.openings[0].opening}`]++;
			},
		],
		[
			'late ACK accepted',
			(r) => {
				stage(r, 'late-ack').response.ok = true;
			},
		],
		[
			'expired preparation admitted',
			(r) => {
				stage(r, 'preparation-expiry').action.receipt.admission = 'admitted';
			},
		],
		[
			'lost history not failed',
			(r) => {
				stage(r, 'lost-terminal-setup-history').action.receipt.runtime.members[
					'workspace-a'
				].report.instances[0].outcome = 'started';
			},
		],
		[
			'frozen admission changed state',
			(r) => {
				stage(r, 'frozen-member').freeze.after.pending = 1;
			},
		],
		[
			'expired receipt replay allowed',
			(r) => {
				stage(r, 'receipt-expiry').duplicate.ok = true;
			},
		],
		[
			'budget fabricated reservation',
			(r) => {
				stage(r, 'full-budgets').reservation.reserved--;
			},
		],
		[
			'before cutoff saved',
			(r) => {
				stage(r, 'participant-close-before-cutoff').receipt.durable.kind = 'saved';
			},
		],
		[
			'after cutoff revision missing',
			(r) => {
				stage(r, 'participant-close-after-cutoff').after.revision = '1';
			},
		],
		[
			'old manager consent reused',
			(r) => {
				stage(r, 'manager-destroyed-after-admission').oldReviewRefusal.ok = true;
			},
		],
		[
			'missing transaction case',
			(r) => {
				stage(r, 'transaction-completion-uncertainty').cases.shift();
			},
		],
		[
			'duplicate transaction case',
			(r) => {
				stage(r, 'transaction-completion-uncertainty').cases[1] = structuredClone(uncertainty(r));
			},
		],
		[
			'reordered uncertainty cases',
			(r) => {
				stage(r, 'transaction-completion-uncertainty').cases.reverse();
			},
		],
		[
			'unarmed real fault',
			(r) => {
				uncertainty(r).fault.armed = false;
			},
		],
		[
			'unadmitted real fault',
			(r) => {
				uncertainty(r).fault.admitted = false;
			},
		],
		[
			'fault wrong action',
			(r) => {
				uncertainty(r).fault.action = 'f'.repeat(32);
			},
		],
		[
			'transaction classified by completion',
			(r) => {
				uncertainty(r).result.receipt.durable.kind = 'completion-outcome-unknown';
			},
		],
		[
			'completion generic unknown',
			(r) => {
				uncertainty(r, 1).result.receipt.durable.kind = 'outcome-unknown';
			},
		],
		[
			'wrong uncertainty request target',
			(r) => {
				uncertainty(r).result.receipt.operation.request.component.componentId = 'editor';
			},
		],
		[
			'wrong uncertainty choice',
			(r) => {
				uncertainty(r).requestedChoice = 'enabled';
			},
		],
		[
			'wrong uncertainty service',
			(r) => {
				uncertainty(r).before.service = 'f'.repeat(32);
			},
		],
		[
			'wrong reviewed revision',
			(r) => {
				uncertainty(r).review.revision = '99';
			},
		],
		[
			'different retained review',
			(r) => {
				uncertainty(r).result.review.review = 'f'.repeat(32);
			},
		],
		[
			'wrong operation review',
			(r) => {
				uncertainty(r).result.receipt.operation.review = 'f'.repeat(32);
			},
		],
		[
			'wrong confirmation review',
			(r) => {
				uncertainty(r).result.confirmation.review = 'f'.repeat(32);
			},
		],
		[
			'wrong confirmation sequence',
			(r) => {
				uncertainty(r).result.confirmation.sequence = '2';
			},
		],
		[
			'no explicit consent',
			(r) => {
				uncertainty(r).result.confirmation.consent = false;
			},
		],
		[
			'not terminal uncertainty',
			(r) => {
				uncertainty(r).result.receipt.terminal = false;
			},
		],
		[
			'not admitted uncertainty',
			(r) => {
				uncertainty(r).result.receipt.admission = 'not-admitted';
			},
		],
		[
			'numeric native sequence',
			(r) => {
				uncertainty(r).result.receipt.sequence = 1;
			},
		],
		[
			'query manufactured receipt',
			(r) => {
				uncertainty(r).query = { terminal: true, durable: { kind: 'transaction-outcome-unknown' } };
			},
		],
		[
			'duplicate fresh action',
			(r) => {
				uncertainty(r).duplicate.action = 'f'.repeat(32);
			},
		],
		[
			'uncertainty setup replay',
			(r) => {
				uncertainty(r).afterOwners[0].attempts.provider = 1;
			},
		],
		[
			'uncertainty owner substitution',
			(r) => {
				uncertainty(r).afterOwners[1].document = 'workspace-a';
			},
		],
		[
			'new review admitted',
			(r) => {
				uncertainty(r).newReview.ok = true;
			},
		],
		[
			'wrong subsequent review error',
			(r) => {
				uncertainty(r).newReview.error.code = 'stale-review';
			},
		],
		[
			'uncertain service still valid',
			(r) => {
				uncertainty(r).status.invalid = false;
			},
		],
		[
			'uncertainty invents runtime success',
			(r) => {
				uncertainty(r).result.receipt.runtime.members['workspace-a'].kind = 'reported';
			},
		],
		[
			'missing replacement round',
			(r) => {
				stage(r, 'shutdown-service-replacement').rounds.pop();
			},
		],
		[
			'reordered replacement phase',
			(r) => {
				replacement(r).phase = 'after-completion';
			},
		],
		[
			'broker not drained',
			(r) => {
				replacement(r).drain.brokerDrained = false;
			},
		],
		[
			'settings not drained',
			(r) => {
				replacement(r).replacement.drain.settingsDrained = false;
			},
		],
		[
			'scheduler not joined',
			(r) => {
				replacement(r).replacement.drain.attachmentSchedulerJoined = false;
			},
		],
		[
			'registry not closed',
			(r) => {
				replacement(r).replacement.drain.registryClosed = false;
			},
		],
		[
			'registry error hidden by ok',
			(r) => {
				replacement(r).replacement.drain.registryError = 'failed';
			},
		],
		[
			'location owner retained',
			(r) => {
				replacement(r).replacement.drain.locationOwnerDropped = false;
			},
		],
		[
			'destruction not confirmed',
			(r) => {
				replacement(r).replacement.destruction.nativeDestroyed = false;
			},
		],
		[
			'destruction wrong old session',
			(r) => {
				replacement(r).replacement.destruction.documents[0].session = 'f'.repeat(32);
			},
		],
		[
			'missing destroyed probe',
			(r) => {
				replacement(r).replacement.destruction.documents.pop();
			},
		],
		[
			'fresh wrong role',
			(r) => {
				replacement(r).replacement.freshDocuments[0].document = 'probe';
			},
		],
		[
			'fresh old document identity',
			(r) => {
				replacement(r).replacement.freshDocuments[0].session =
					replacement(r).replacement.oldDocuments[0].session;
			},
		],
		[
			'fresh old service',
			(r) => {
				replacement(r).freshStatus.service = replacement(r).oldStatus.service;
			},
		],
		[
			'fresh invalid service',
			(r) => {
				replacement(r).freshStatus.invalid = true;
			},
		],
		[
			'fresh wrong attachment',
			(r) => {
				replacement(r).freshStatus.members[0].attachment =
					replacement(r).oldStatus.members[0].attachment;
			},
		],
		[
			'fresh wrong member session',
			(r) => {
				replacement(r).freshStatus.members[0].session = 'f'.repeat(32);
			},
		],
		[
			'fresh old opening ticket',
			(r) => {
				replacement(r).freshStatus.members[0].openings[0].ticket =
					replacement(r).oldStatus.members[0].openings[0].ticket;
			},
		],
		[
			'fresh old opening identity',
			(r) => {
				replacement(r).freshStatus.members[0].openings[0].opening =
					replacement(r).oldStatus.members[0].openings[0].opening;
			},
		],
		[
			'fresh duplicate opening ticket',
			(r) => {
				replacement(r).freshStatus.members[0].openings[1].ticket =
					replacement(r).freshStatus.members[0].openings[0].ticket;
			},
		],
		[
			'fresh opening not live',
			(r) => {
				replacement(r).freshStatus.members[0].openings[0].state = 'closed';
			},
		],
		[
			'fresh manufactured observations',
			(r) => {
				replacement(r).replacement.freshObservations[0].cases[0].name = 'fake';
			},
		],
		[
			'retired service accepted',
			(r) => {
				replacement(r).staleService.ok = true;
			},
		],
		[
			'retired document accepted',
			(r) => {
				replacement(r).staleDocument.ok = true;
			},
		],
		[
			'old result resolved',
			(r) => {
				replacement(r).oldResult.ok = true;
			},
		],
		[
			'historical outcome claimed',
			(r) => {
				replacement(r, 1).historicalOutcomeResolved = true;
			},
		],
		[
			'replay durable write',
			(r) => {
				replacement(r).afterReplayCurrent.revision = '2';
			},
		],
		[
			'replay setup attempt',
			(r) => {
				replacement(r).afterReplayOwners[0].attempts.provider = 1;
			},
		],
		[
			'fresh current wrong service',
			(r) => {
				replacement(r).freshCurrent.service = 'f'.repeat(32);
			},
		],
		[
			'fresh current wrong revision',
			(r) => {
				replacement(r).freshCurrent.revision = '3';
			},
		],
		[
			'fresh inherits action sequence',
			(r) => {
				replacement(r).freshCurrent.nextActionSequence = '2';
			},
		],
		[
			'transaction unexpectedly committed',
			(r) => {
				replacement(r, 1).recoveredCurrent.revision = '2';
				replacement(r, 1).afterReplayCurrent.revision = '2';
				replacement(r, 1).freshCurrent.revision = '2';
				replacement(r, 1).freshCurrent.base.source.revision = '2';
			},
		],
		[
			'completion not committed',
			(r) => {
				replacement(r, 2).recoveredCurrent.revision = '1';
				replacement(r, 2).afterReplayCurrent.revision = '1';
				replacement(r, 2).freshCurrent.revision = '1';
				replacement(r, 2).freshCurrent.base.source.revision = '1';
			},
		],
		[
			'recovered wrong choice',
			(r) => {
				replacement(r, 2).recoveredCurrent.providerChoice = true;
				replacement(r, 2).afterReplayCurrent.providerChoice = true;
			},
		],
		[
			'missing fresh explicit action',
			(r) => {
				delete replacement(r, 2).freshAction;
			},
		],
		[
			'fresh action not saved',
			(r) => {
				replacement(r, 2).freshAction.receipt.durable.kind = 'completion-outcome-unknown';
			},
		],
		[
			'fresh action old review',
			(r) => {
				replacement(r, 2).freshAction.review.review = uncertainty(r).review.review;
			},
		],
		[
			'fresh action reused identity',
			(r) => {
				replacement(r, 2).freshAction.receipt.action = uncertainty(r).result.receipt.action;
			},
		],
		[
			'fresh action wrong revision',
			(r) => {
				replacement(r, 2).freshAction.receipt.durable.revision = '2';
			},
		],
		[
			'final registry error',
			(r) => {
				stage(r, 'awaited-broker-settings-registry-cleanup').registryError = 'error';
			},
		],
		[
			'earlier failed cleanup',
			(r) => {
				stage(r, 'awaited-broker-settings-registry-cleanup').allRoundsClean = false;
			},
		],
	];
	for (const [name, mutate] of mutations) {
		await t.test(name, () => {
			const report = fullFaultFixture();
			mutate(report);
			assert.throws(() => parseEnablementReport(output(report), runId, 'faults'));
		});
	}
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
