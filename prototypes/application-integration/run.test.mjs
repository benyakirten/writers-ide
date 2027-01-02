import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
	mkdtemp,
	mkdir,
	readFile,
	lstat,
	writeFile,
	rm,
	realpath,
	symlink,
} from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
	execute,
	parseReport,
	parseShutdownReport,
	parseUpgradeReport,
	executeUpgradeCampaign,
	upgradeScenarios,
	requiredStages,
	validateCurrentSeed,
	verifyOwnership,
} from './run.mjs';

import {
	EnvironmentUnavailable,
	nativeParentPath,
	parseEnvironmentProbe,
	requireAvailableEnvironment,
} from './platform.mjs';

const runId = 'a'.repeat(32);
const marker = 'APPLICATION_INTEGRATION_RESULT ';
function report(policy = 'strict-baseline') {
	return {
		version: 1,
		runId,
		ok: true,
		cleanupComplete: true,
		nativeStages: [
			...requiredStages,
			policy === 'strict-baseline'
				? 'packaged-strict-csp-blocks-resource-connectivity'
				: 'packaged-actual-requester-inert-resource-access',
		].map((name) => ({ name, ok: true })),
		fixture: {
			resourcePolicy: policy,
			publicationAttempted: false,
			preseededSchema: 3,
			nativeSourceSha256: 'b'.repeat(64),
			frontendDistSha256: 'c'.repeat(64),
			replacement: {
				ok: true,
				frontendReattached: true,
				cleanupComplete: true,
				previous: { epoch: 'old' },
				current: { epoch: 'new', revision: '0' },
			},
			resourceRequestStatuses: { 'workspace-a': 200, 'workspace-b': 200, manager: 403, probe: 403 },
		},
	};
}
function parse(value, policy = 'strict-baseline') {
	return parseReport(marker + JSON.stringify(value), runId, policy);
}
test('accepts only complete native campaigns, not frontend case aggregates', () => {
	assert.equal(parse(report()).ok, true);
	assert.equal(parse(report('requester-denial'), 'requester-denial').ok, true);
	const value = report();
	value.nativeStages.pop();
	assert.throws(() => parse(value), /policy-specific/);
	assert.throws(() => parse({ ok: true, cases: [{ ok: true }] }), /incomplete/);
});
test('rejects failed native stages, missing cleanup, publication and wrong run attribution', () => {
	for (const mutate of [
		(value) => {
			value.nativeStages[0].ok = false;
		},
		(value) => {
			value.cleanupComplete = false;
		},
		(value) => {
			value.fixture.publicationAttempted = true;
		},
		(value) => {
			value.runId = 'd'.repeat(32);
		},
		(value) => {
			value.fixture.nativeSourceSha256 = '';
		},
	]) {
		const value = report();
		mutate(value);
		assert.throws(() => parse(value));
	}
});
test('requires every current stage and lower-revision frontend replacement', () => {
	for (const name of requiredStages) {
		const value = report();
		value.nativeStages = value.nativeStages.filter((stage) => stage.name !== name);
		assert.throws(() => parse(value), /Required native stage/);
	}
	const value = report();
	value.fixture.replacement.frontendReattached = false;
	assert.throws(() => parse(value), /replacement/);
});
test('default and enablement seeds require the current registry schema', () => {
	for (const scenario of [null, 'normal', 'faults']) {
		const seed = {
			runId,
			schema: 3,
			closed: true,
			preseeded: true,
			publicationAttempted: false,
			...(scenario ? { campaign: 'enablement', scenario } : {}),
		};
		validateCurrentSeed(seed, runId, scenario);
		for (const schema of [1, 2, 4]) {
			assert.throws(() => validateCurrentSeed({ ...seed, schema }, runId, scenario));
		}
	}
});
test('old and unsupported schema evidence cannot validate current startup', () => {
	for (const schema of [1, 2, 4]) {
		const staleSchema = report();
		staleSchema.fixture.preseededSchema = schema;
		assert.throws(() => parse(staleSchema));
		const staleStage = report();
		staleStage.nativeStages = staleStage.nativeStages.map((stage) =>
			stage.name === 'strict-schema3-owned-startup'
				? { name: `strict-schema${schema}-owned-startup`, ok: true }
				: stage,
		);
		assert.throws(() => parse(staleStage), /Required native stage/);
	}
});
test('denial policy requires an allowed workspace positive control and manager/probe denial', () => {
	const value = report('requester-denial');
	value.fixture.resourceRequestStatuses['workspace-a'] = 403;
	assert.throws(() => parse(value, 'requester-denial'), /positive-control/);
});
test('rejects multiple, malformed or oversized completion reports', () => {
	const line = marker + JSON.stringify(report());
	assert.throws(() => parseReport(line + '\n' + line, runId, 'strict-baseline'), /one bounded/);
	assert.throws(() => parseReport(marker + '{', runId, 'strict-baseline'));
	assert.throws(
		() => parseReport(marker + ' '.repeat(128 * 1024), runId, 'strict-baseline'),
		/bounded/,
	);
});
const shutdownScenarios = ['slow', 'failure', 'active-save', 'force'];
function shutdownReport(scenario) {
	const forced = scenario === 'force';
	return {
		version: 1,
		runId,
		shutdownScenario: scenario,
		ok: !forced,
		cleanupComplete: !forced,
		shutdown: {
			version: 1,
			phase: forced ? 'forced' : 'complete',
			failure: scenario === 'failure' ? 'Simulated native finalization failure' : null,
		},
		fixture: {
			nativeSourceSha256: 'b'.repeat(64),
			frontendDistSha256: 'c'.repeat(64),
			publicationAttempted: false,
		},
		nativeStages: [
			'shutdown-window-connected',
			'shutdown-default-keep-waiting',
			'shutdown-peer-authority-denied',
			'shutdown-confirmation-cancelled',
			'shutdown-no-automatic-force',
			'shutdown-close-prevented',
			'shutdown-settings-authority-denied',
			'shutdown-exact-force-warning',
			'shutdown-reload-new-lifetime',
			'shutdown-reload-channel-connected',
			'shutdown-reload-default-keep-waiting',
			'shutdown-reload-stale-confirmation-denied',
			...(forced
				? ['shutdown-force-confirmed']
				: [
						'shutdown-cleanup-awaited',
						'shutdown-status-scheduler-awaited',
						'native-watchdog-not-expired',
					]),
			...(scenario === 'failure'
				? ['shutdown-failure-immediate', 'shutdown-original-failure-preserved']
				: []),
			...(scenario === 'active-save'
				? ['shutdown-active-save-admitted', 'shutdown-active-save-drained']
				: []),
		].map((name) => ({ name, ok: true })),
	};
}
function parseShutdown(value, scenario = value.shutdownScenario) {
	return parseShutdownReport(marker + JSON.stringify(value), runId, scenario);
}
test('shutdown campaigns distinguish clean completion from expected forced failure', () => {
	for (const scenario of shutdownScenarios) {
		const value = shutdownReport(scenario);
		assert.deepEqual(parseShutdown(value), value);
		assert.equal(parseShutdown(value).ok, scenario !== 'force');
		assert.throws(() => parse(value));
	}
	assert.throws(() => parseShutdown(report(), 'slow'));
	assert.throws(() => parseShutdown(shutdownReport('unknown')));
});
test('shutdown campaigns require every common and scenario-specific successful stage', () => {
	for (const scenario of shutdownScenarios) {
		for (const { name } of shutdownReport(scenario).nativeStages) {
			const missing = shutdownReport(scenario);
			missing.nativeStages = missing.nativeStages.filter((stage) => stage.name !== name);
			assert.throws(() => parseShutdown(missing), /Required native shutdown stage/);
			const failed = shutdownReport(scenario);
			failed.nativeStages.find((stage) => stage.name === name).ok = false;
			assert.throws(() => parseShutdown(failed), /incomplete/);
		}
	}
});
test('shutdown campaigns reject wrong outcomes, attribution and malformed stage lists', () => {
	for (const scenario of shutdownScenarios) {
		for (const mutate of [
			(value) => {
				value.version = 2;
			},
			(value) => {
				value.runId = 'd'.repeat(32);
			},
			(value) => {
				value.shutdownScenario = 'other';
			},
			(value) => {
				value.ok = !value.ok;
			},
			(value) => {
				value.cleanupComplete = !value.cleanupComplete;
			},
			(value) => {
				value.shutdown.version = 2;
			},
			(value) => {
				value.shutdown.phase = 'failed';
			},
			(value) => {
				value.shutdown.failure = 'different failure';
			},
			(value) => {
				delete value.shutdown;
			},
			(value) => {
				value.fixture.publicationAttempted = true;
			},
			(value) => {
				delete value.fixture.publicationAttempted;
			},
			(value) => {
				value.fixture.nativeSourceSha256 = '';
			},
			(value) => {
				value.fixture.frontendDistSha256 = 'g'.repeat(64);
			},
			(value) => {
				value.nativeStages = undefined;
			},
			(value) => {
				value.nativeStages.push(null);
			},
			(value) => {
				value.nativeStages.push({ name: 1, ok: true });
			},
			(value) => {
				value.nativeStages.push({ name: 'not-boolean', ok: 1 });
			},
			(value) => {
				value.nativeStages = Array(129).fill({ name: 'extra', ok: true });
			},
		]) {
			const value = shutdownReport(scenario);
			mutate(value);
			assert.throws(() => parseShutdown(value, scenario));
		}
	}
	const failure = shutdownReport('failure');
	failure.shutdown.failure = null;
	assert.throws(() => parseShutdown(failure));
});
test('shutdown reports must be single, bounded and valid JSON', () => {
	const line = marker + JSON.stringify(shutdownReport('slow'));
	for (const output of ['', marker + '{', line + '\n' + line, marker + ' '.repeat(128 * 1024)]) {
		assert.throws(() => parseShutdownReport(output, runId, 'slow'));
	}
	assert.throws(() => parseShutdown(null, 'slow'));
});
const commonUpgradeStages = [
	'upgrade-common-records-preserved',
	'upgrade-schema-version',
	'upgrade-retained-evidence-preserved',
	'upgrade-backup-bounds',
	'upgrade-backup-evidence',
	'upgrade-awaited-cleanup',
];
const readyUpgradeStages = [
	'upgrade-selected-owned-startup',
	'upgrade-authoritative-settings',
	'upgrade-packaged-manager-workspaces-ready',
	'upgrade-clean-reopen-settings-preserved',
];
const refusalUpgradeStages = [
	'upgrade-expected-refusal',
	'upgrade-no-ready-service-on-refusal',
	'upgrade-ownership-retained-through-cleanup',
	'upgrade-ownership-retained-after-cleanup',
];
function upgradeReport(scenario) {
	const ready = scenario === 'current';
	const schema = scenario === 'current' ? 3 : 4;
	return {
		version: 1,
		runId,
		upgradeScenario: scenario,
		startupOutcome: ready ? 'ready' : 'refused',
		ok: ready,
		cleanupComplete: true,
		nativeStages: [
			...commonUpgradeStages,
			...(ready ? readyUpgradeStages : refusalUpgradeStages),
		].map((name) => ({ name, ok: true })),
		fixture: {
			nativeSourceSha256: 'b'.repeat(64),
			frontendDistSha256: 'c'.repeat(64),
			publicationAttempted: false,
		},
		upgrade: {
			sourceSchemaBefore: schema,
			sourceSchemaAfter: schema,
			backupCount: { current: 2, unknown: 0 }[scenario],
			backupBytes: { current: 16 * 1024 * 1024, unknown: 0 }[scenario],
			maxBackupCount: 2,
			maxDatabaseBytes: 8 * 1024 * 1024,
			maxEvidenceBytes: 16 * 1024 * 1024,
			auxiliaryReservationBytes: 512 * 1024,
			commonRecordsPreserved: true,
			retainedEvidencePreserved: true,
			backupValidated: true,
			settings: ready
				? {
						revision: '3',
						limits: {
							payload: { maxBytes: 8_388_608, maxDepth: 64, maxEntries: 100_000 },
							maxComponentBytes: 33_554_432,
							maxWindowBytes: 134_217_728,
							maxCallerPending: 9,
							maxProviderPending: 64,
							maxWindowPending: 256,
						},
					}
				: null,
			refusalKind: ready ? null : 'unsupported-schema',
			refusalReason: ready
				? null
				: 'registry recovery required: unsupported registry schema version 4',
		},
	};
}
function parseUpgrade(value, scenario = value?.upgradeScenario) {
	return parseUpgradeReport(marker + JSON.stringify(value), runId, scenario);
}
test('current and unknown outcomes preserve native success versus expected refusal', () => {
	assert.deepEqual(upgradeScenarios, ['current', 'unknown']);
	assert.equal(2 + shutdownScenarios.length + upgradeScenarios.length, 8);
	for (const scenario of upgradeScenarios) {
		const value = upgradeReport(scenario);
		assert.deepEqual(parseUpgrade(value), value);
		assert.throws(() => parse(value));
		assert.throws(() => parseShutdown(value, 'slow'));
		for (const { name } of value.nativeStages) {
			const missing = structuredClone(value);
			missing.nativeStages = missing.nativeStages.filter((stage) => stage.name !== name);
			assert.throws(() => parseUpgrade(missing), /Required native upgrade stage/);
			const failed = structuredClone(value);
			failed.nativeStages.find((stage) => stage.name === name).ok = false;
			assert.throws(() => parseUpgrade(failed));
		}
	}
});
test('removed upgrade scenarios are refused before running a child', async () => {
	const line = marker + JSON.stringify(upgradeReport('current'));
	for (const scenario of ['upgrade', 'occupied', 'count-full', 'bytes-full']) {
		assert.throws(() => parseUpgradeReport(line, runId, scenario));
		await assert.rejects(
			executeUpgradeCampaign({
				scenario,
				executeChild: async () => assert.fail('removed scenarios must not run a child'),
			}),
			/Unknown upgrade scenario/,
		);
	}
});
test('current and unknown reports require their exact schema versions', () => {
	for (const scenario of upgradeScenarios) {
		for (const field of ['sourceSchemaBefore', 'sourceSchemaAfter']) {
			const expectedSchema = scenario === 'current' ? 3 : 4;
			for (const schema of [1, 2, 3, 4]) {
				if (schema === expectedSchema) {
					continue;
				}
				const value = upgradeReport(scenario);
				value.upgrade[field] = schema;
				assert.throws(() => parseUpgrade(value));
			}
		}
	}
});
test('upgrade reports reject wrong outcomes, hashes, schemas, bounds and preservation evidence', () => {
	for (const scenario of upgradeScenarios) {
		for (const field of [
			'sourceSchemaBefore',
			'sourceSchemaAfter',
			'backupCount',
			'backupBytes',
			'maxBackupCount',
			'maxDatabaseBytes',
			'maxEvidenceBytes',
			'auxiliaryReservationBytes',
		]) {
			for (const invalid of [undefined, -1, '1', 1.5, 99_999_999]) {
				const value = upgradeReport(scenario);
				value.upgrade[field] = invalid;
				assert.throws(() => parseUpgrade(value), `${scenario}: ${field}=${invalid}`);
			}
		}
		for (const field of [
			'commonRecordsPreserved',
			'retainedEvidencePreserved',
			'backupValidated',
		]) {
			const value = upgradeReport(scenario);
			value.upgrade[field] = false;
			assert.throws(() => parseUpgrade(value));
		}
		for (const mutate of [
			(v) => {
				v.version = 2;
			},
			(v) => {
				v.runId = 'd'.repeat(32);
			},
			(v) => {
				v.upgradeScenario = 'other';
			},
			(v) => {
				v.ok = !v.ok;
			},
			(v) => {
				v.startupOutcome = v.ok ? 'refused' : 'ready';
			},
			(v) => {
				v.cleanupComplete = false;
			},
			(v) => {
				delete v.fixture;
			},
			(v) => {
				v.fixture.publicationAttempted = true;
			},
			(v) => {
				delete v.fixture.publicationAttempted;
			},
			(v) => {
				v.fixture.nativeSourceSha256 = 123;
			},
			(v) => {
				v.fixture.frontendDistSha256 = 'g'.repeat(64);
			},
			(v) => {
				v.nativeStages = null;
			},
			(v) => {
				v.nativeStages.push(null);
			},
			(v) => {
				v.nativeStages.push({ name: 1, ok: true });
			},
			(v) => {
				v.nativeStages.push({ name: 'extra', ok: 1 });
			},
			(v) => {
				v.nativeStages = Array(129).fill({ name: 'extra', ok: true });
			},
			(v) => {
				delete v.upgrade;
			},
			(v) => {
				delete v.upgrade.settings;
			},
			(v) => {
				v.upgrade.refusalReason = v.ok ? 'unexpected' : '';
			},
		]) {
			const value = upgradeReport(scenario);
			mutate(value);
			assert.throws(() => parseUpgrade(value, scenario));
		}
	}
});
test('upgrade refusal kinds and exact wrapped reasons must agree with the expected scenario', () => {
	for (const scenario of upgradeScenarios) {
		for (const kind of [
			undefined,
			'unknown-kind',
			null,
			'unsupported-schema',
			'occupied-evidence',
			'evidence-capacity',
			1,
		]) {
			const value = upgradeReport(scenario);
			if (kind === value.upgrade.refusalKind) {
				continue;
			}
			value.upgrade.refusalKind = kind;
			assert.throws(() => parseUpgrade(value), /refusal kind or reason/);
		}
		for (const reason of [
			undefined,
			null,
			'',
			'registry unavailable: busy',
			'busy',
			'registry recovery required: unsupported registry schema version 1',
			'registry recovery required: unsupported registry schema version 2',
			'registry recovery required: unsupported registry schema version 3',
			'registry recovery required: unsupported registry schema version 4: unrelated failure',
			1,
		]) {
			const value = upgradeReport(scenario);
			if (reason === value.upgrade.refusalReason) {
				continue;
			}
			value.upgrade.refusalReason = reason;
			assert.throws(() => parseUpgrade(value), /refusal kind or reason/);
		}
		for (const other of upgradeScenarios) {
			const value = upgradeReport(scenario);
			const otherProof = upgradeReport(other).upgrade;
			if (otherProof.refusalReason === value.upgrade.refusalReason) {
				continue;
			}
			// Keep the scenario's valid kind while substituting another scenario's reason.
			value.upgrade.refusalReason = otherProof.refusalReason;
			assert.throws(() => parseUpgrade(value), /refusal kind or reason/);
			value.upgrade.refusalKind = otherProof.refusalKind;
			assert.throws(() => parseUpgrade(value), /refusal kind or reason/);
		}
		if (scenario !== 'current') {
			for (const mutate of [
				(reason) => reason.replace(/^registry [^:]+: /, ''),
				(reason) => reason + ' ',
				(reason) => reason.replace(/^registry [^:]+:/, 'registry unavailable:'),
			]) {
				const value = upgradeReport(scenario);
				value.upgrade.refusalReason = mutate(value.upgrade.refusalReason);
				assert.throws(() => parseUpgrade(value), /refusal kind or reason/);
			}
		}
	}
});

test('current opening requires preserved nondefault revision 3; refusals have no ready settings', () => {
	for (const scenario of ['current']) {
		for (const mutate of [
			(v) => {
				v.upgrade.settings.revision = '2';
			},
			(v) => {
				v.upgrade.settings.revision = Number(v.upgrade.settings.revision);
			},
			(v) => {
				v.upgrade.settings.limits.maxCallerPending = 10;
			},
			(v) => {
				v.upgrade.settings.limits.payload.maxDepth = 1;
			},
			(v) => {
				v.upgrade.settings.extra = true;
			},
		]) {
			const value = upgradeReport(scenario);
			mutate(value);
			assert.throws(() => parseUpgrade(value), /settings/);
		}
	}
	for (const scenario of upgradeScenarios.slice(1)) {
		const value = upgradeReport(scenario);
		value.upgrade.settings = upgradeReport('current').upgrade.settings;
		assert.throws(() => parseUpgrade(value));
		value.upgrade.settings = null;
		value.nativeStages.push({ name: readyUpgradeStages[0], ok: true });
		assert.throws(() => parseUpgrade(value), /ready-service/);
	}
});
test('upgrade reports require one bounded valid report and a recognized scenario', () => {
	const line = marker + JSON.stringify(upgradeReport('current'));
	for (const output of [
		'',
		marker + '{',
		marker + 'null',
		line + '\n' + line,
		marker + ' '.repeat(128 * 1024),
	]) {
		assert.throws(() => parseUpgradeReport(output, runId, 'current'));
	}
	assert.throws(() => parseUpgradeReport(line, runId, 'other'));
});

test('upgrade execution uses matching seed/native flags and explicit exits; only verified ready scratch is removed', async () => {
	for (const scenario of upgradeScenarios) {
		const runDirectory = await realpath(await mkdtemp(path.join(tmpdir(), 'upgrade-runner-test-')));
		const parent = path.join(runDirectory, 'scratch');
		await mkdir(parent);
		await writeFile(
			path.join(parent, '.application-integration-owner.json'),
			JSON.stringify({ schema: 1, runId }),
		);
		const value = upgradeReport(scenario);
		const nativeText = JSON.stringify(value);
		const calls = [];
		try {
			const result = await executeUpgradeCampaign({
				executable: 'native',
				seedExecutable: 'seed',
				parent,
				runId,
				scenario,
				runDirectory,
				env: process.env,
				executeChild: async (command, args, options) => {
					calls.push({ command, args, options });
					if (command === 'seed') {
						return (
							'APPLICATION_INTEGRATION_SEED ' +
							JSON.stringify({
								version: 1,
								runId,
								upgradeScenario: scenario,
								schema: value.upgrade.sourceSchemaBefore,
								closed: true,
								preseeded: true,
								publicationAttempted: false,
							})
						);
					}
					await writeFile(path.join(parent, 'native-result.json'), nativeText);
					return marker + nativeText;
				},
			});
			assert.equal(calls.length, 2);
			assert.deepEqual(calls[0].args, [
				'--parent',
				nativeParentPath(parent),
				'--run-id',
				runId,
				'--upgrade-scenario',
				scenario,
			]);
			assert.deepEqual(calls[0].args, calls[1].args);
			assert.equal(calls[1].options.expectedCode, value.ok ? 0 : 1);
			assert.equal(result.expectedRefusal, !value.ok);
			assert.equal(result.scratchRetained, !value.ok);
			assert.deepEqual(result.report, value);
			assert.equal(
				await readFile(path.join(runDirectory, 'native-result.json'), 'utf8'),
				nativeText,
			);
			if (value.ok) {
				await assert.rejects(lstat(parent), { code: 'ENOENT' });
			} else {
				assert.equal((await lstat(parent)).isDirectory(), true);
			}
		} finally {
			await rm(runDirectory, { recursive: true, force: true });
		}
	}
});

test('upgrade failures retain scratch and reject invalid seed, native file, cleanup ownership and child failure', async () => {
	for (const failure of [
		'seed-schema',
		'seed-scenario',
		'seed-duplicate',
		'seed-publication',
		'seed-closed',
		'seed-version',
		'seed-run',
		'seed-preseeded',
		'seed-oversized',
		'native-mismatch',
		'native-missing',
		'native-linked',
		'native-oversized',
		'ownership',
		'child',
		'report',
	]) {
		const runDirectory = await realpath(
			await mkdtemp(path.join(tmpdir(), 'upgrade-failure-test-')),
		);
		const parent = path.join(runDirectory, 'scratch');
		await mkdir(parent);
		await writeFile(
			path.join(parent, '.application-integration-owner.json'),
			JSON.stringify({ schema: 1, runId: failure === 'ownership' ? 'b'.repeat(32) : runId }),
		);
		let nativeCalled = false;
		try {
			await assert.rejects(
				executeUpgradeCampaign({
					executable: 'native',
					seedExecutable: 'seed',
					parent,
					runId,
					scenario: 'current',
					runDirectory,
					env: process.env,
					executeChild: async (command) => {
						if (command === 'seed') {
							const seed = {
								version: 1,
								runId,
								upgradeScenario: 'current',
								schema: 3,
								closed: true,
								preseeded: true,
								publicationAttempted: false,
							};
							const field = {
								'seed-schema': 'schema',
								'seed-scenario': 'upgradeScenario',
								'seed-publication': 'publicationAttempted',
								'seed-closed': 'closed',
								'seed-version': 'version',
								'seed-run': 'runId',
								'seed-preseeded': 'preseeded',
							}[failure];
							if (field) {
								delete seed[field];
							}
							const line = 'APPLICATION_INTEGRATION_SEED ' + JSON.stringify(seed);
							return failure === 'seed-duplicate'
								? line + '\n' + line
								: failure === 'seed-oversized'
									? line + ' '.repeat(128 * 1024)
									: line;
						}
						nativeCalled = true;
						if (failure === 'child') {
							throw new Error('Child failed: code=1');
						}
						const value = upgradeReport('current');
						const filename = path.join(parent, 'native-result.json');
						if (failure === 'native-linked') {
							await writeFile(path.join(parent, 'other.json'), JSON.stringify(value));
							await symlink(path.join(parent, 'other.json'), filename);
						} else if (failure !== 'native-missing') {
							await writeFile(
								filename,
								failure === 'native-oversized'
									? ' '.repeat(128 * 1024 + 1)
									: JSON.stringify(failure === 'native-mismatch' ? { ...value, ok: false } : value),
							);
						}
						if (failure === 'report') {
							value.cleanupComplete = false;
						}
						return marker + JSON.stringify(value);
					},
				}),
			);
			assert.equal(nativeCalled, !failure.startsWith('seed-'));
			assert.equal((await lstat(parent)).isDirectory(), true);
		} finally {
			await rm(runDirectory, { recursive: true, force: true });
		}
	}
});

test('refusal exit 1 is explicit and still rejects wrong exits, signals, watchdogs and output overflow', async () => {
	const options = {
		cwd: path.dirname(fileURLToPath(import.meta.url)),
		env: process.env,
		expectedCode: 1,
	};
	assert.equal(await execute(process.execPath, ['-e', 'process.exitCode=1'], options), '');
	for (const code of [0, 2, 3]) {
		await assert.rejects(
			execute(process.execPath, ['-e', `process.exitCode=${code}`], options),
			process.platform === 'win32' && code === 3 ? /launcher failed/ : new RegExp(`code=${code}`),
		);
	}
	await assert.rejects(
		execute(process.execPath, ['-e', 'process.exitCode=1'], { ...options, expectedCode: 0 }),
		/code=1/,
	);
	await assert.rejects(
		execute(process.execPath, ['-e', 'process.kill(process.pid, "SIGTERM")'], {
			...options,
			// Windows reports a numeric termination status, not a POSIX signal.
			expectedCode: process.platform === 'win32' ? 0 : options.expectedCode,
		}),
		process.platform === 'win32' ? /code=1|launcher failed/ : /signal=SIGTERM/,
	);
	await assert.rejects(
		execute(process.execPath, ['-e', 'setInterval(()=>{},1000)'], { ...options, timeout: 100 }),
		/deadline/,
	);
	await assert.rejects(
		execute(process.execPath, ['-e', 'console.log("x".repeat(2048)); process.exitCode=1'], {
			...options,
			budget: 128,
		}),
		/budget/,
	);
});

test('ownership verification refuses wrong markers and linked cleanup parents', async () => {
	const temporary = await mkdtemp(path.join(tmpdir(), 'application-runner-test-'));
	const parent = await realpath(temporary);
	const linked = parent + '-link';
	try {
		const filename = path.join(parent, '.application-integration-owner.json');
		await assert.rejects(verifyOwnership(parent, runId));
		await writeFile(filename, JSON.stringify({ schema: 1, runId }));
		await verifyOwnership(parent, runId);
		await assert.rejects(verifyOwnership(parent, 'b'.repeat(32)), /mismatch/);
		await symlink(parent, linked, process.platform === 'win32' ? 'junction' : 'dir');
		await assert.rejects(verifyOwnership(linked, runId), /canonical/);
	} finally {
		await rm(linked, { force: true });
		await rm(parent, { force: true, recursive: true });
	}
});
test('child execution rejects unsuccessful processes and oversized output', async () => {
	const cwd = path.dirname(fileURLToPath(import.meta.url));
	await assert.rejects(
		execute(process.execPath, ['-e', 'process.exitCode=3'], { cwd, env: process.env }),
		process.platform === 'win32' ? /launcher failed/ : /code=3/,
	);
	await assert.rejects(
		execute(process.execPath, ['-e', 'console.log("x".repeat(2048))'], {
			cwd,
			env: process.env,
			budget: 128,
		}),
		/budget/,
	);
});
test('exit code 2 requires explicit expectation and does not permit signals or watchdog failures', async () => {
	const cwd = path.dirname(fileURLToPath(import.meta.url));
	const options = { cwd, env: process.env, expectedCode: 2 };
	await assert.rejects(
		execute(process.execPath, ['-e', 'process.exitCode=2'], { cwd, env: process.env }),
		/code=2/,
	);
	assert.equal(await execute(process.execPath, ['-e', 'process.exitCode=2'], options), '');
	await assert.rejects(execute(process.execPath, ['-e', 'process.exitCode=0'], options), /code=0/);
	await assert.rejects(
		execute(process.execPath, ['-e', 'process.kill(process.pid, "SIGTERM")'], {
			...options,
			// Windows reports a numeric termination status, not a POSIX signal.
			expectedCode: process.platform === 'win32' ? 0 : options.expectedCode,
		}),
		process.platform === 'win32' ? /code=1|launcher failed/ : /signal=SIGTERM/,
	);
	await assert.rejects(
		execute(process.execPath, ['-e', 'setInterval(()=>{},1000)'], { ...options, timeout: 100 }),
		/deadline/,
	);
	await assert.rejects(
		execute(process.execPath, ['-e', 'console.log("x".repeat(2048)); process.exitCode=2'], {
			...options,
			budget: 128,
		}),
		/budget/,
	);
});
test(
	'POSIX probe JSON uses stdout while stderr warnings remain in bounded logs',
	{ skip: process.platform === 'win32' },
	async (t) => {
		const directory = await mkdtemp(path.join(tmpdir(), 'fixture-probe-streams-'));
		t.after(() => rm(directory, { recursive: true, force: true }));
		const log = path.join(directory, 'environment.log');
		const value = { available: true, reason: null, details: { gtkInitCheck: true } };
		const json = JSON.stringify(value);
		const output = await execute(
			process.execPath,
			[
				'-e',
				`console.error('dbind-WARNING: accessibility bus unavailable'); console.log(${JSON.stringify(json)});`,
			],
			{
				cwd: directory,
				env: process.env,
				log,
				stdoutOnly: true,
			},
		);
		assert.deepEqual(parseEnvironmentProbe(output, 'linux'), value);
		const retained = await readFile(log, 'utf8');
		assert.match(retained, /dbind-WARNING/);
		assert(retained.includes(json));
	},
);

test(
	'POSIX stdout-only capture preserves probe exit, combined budget and strict JSON checks',
	{ skip: process.platform === 'win32' },
	async () => {
		const options = {
			cwd: path.dirname(fileURLToPath(import.meta.url)),
			env: process.env,
			stdoutOnly: true,
		};
		const json = JSON.stringify({ available: true, reason: null, details: {} });
		await assert.rejects(
			execute(
				process.execPath,
				['-e', `console.log(${JSON.stringify(json)}); process.exitCode = 125;`],
				options,
			),
			/code=125/,
		);
		await assert.rejects(
			execute(
				process.execPath,
				['-e', 'process.stdout.write("x".repeat(100)); process.stderr.write("y".repeat(100));'],
				{ ...options, budget: 150 },
			),
			/budget/,
		);
		const negative = JSON.stringify({
			available: false,
			reason: 'webkit-unavailable',
			details: {},
		});
		const negativeOutput = await execute(
			process.execPath,
			['-e', `console.error('GTK warning'); console.log(${JSON.stringify(negative)});`],
			options,
		);
		assert.throws(
			() => requireAvailableEnvironment(parseEnvironmentProbe(negativeOutput, 'linux')),
			EnvironmentUnavailable,
		);
		const stderrOnly = await execute(
			process.execPath,
			['-e', `console.error(${JSON.stringify(json)});`],
			options,
		);
		assert.throws(
			() => parseEnvironmentProbe(stderrOnly, 'linux'),
			/Malformed environment probe JSON/,
		);
		for (const text of [`warning on stdout\n${json}`, `${json}\n${json}`, 'not JSON']) {
			const output = await execute(
				process.execPath,
				['-e', `console.log(${JSON.stringify(text)});`],
				options,
			);
			assert.throws(
				() => parseEnvironmentProbe(output, 'linux'),
				/Malformed environment probe JSON/,
			);
		}
	},
);

test('probe execution errors, launcher errors, deadlines and malformed results remain failures', async () => {
	for (const { script, options = {} } of [
		{ script: 'process.exit(125)' },
		{ script: 'console.log("not JSON")' },
		{ script: 'setInterval(() => {}, 1000)', options: { timeout: 100 } },
		{ script: 'console.log("x".repeat(2048))', options: { budget: 128 } },
	]) {
		await assert.rejects(
			(async () => {
				const output = await execute(process.execPath, ['-e', script], {
					cwd: path.dirname(fileURLToPath(import.meta.url)),
					env: process.env,
					...options,
				});
				requireAvailableEnvironment(parseEnvironmentProbe(output, process.platform));
			})(),
			(error) => error instanceof Error && !(error instanceof EnvironmentUnavailable),
		);
	}
});

test('child arguments containing spaces, quotes and shell syntax stay literal', async () => {
	const args = ['', 'with spaces', 'a"quote', 'trailing\\', '& echo unsafe', '%PATH%', '$HOME'];
	const output = await execute(
		process.execPath,
		['-e', 'console.log(JSON.stringify(process.argv.slice(1)))', ...args],
		{
			cwd: path.dirname(fileURLToPath(import.meta.url)),
			env: process.env,
		},
	);
	assert.deepEqual(JSON.parse(output.trim()), args);
});

test('successful leader exit still awaits termination of ignored-stdio descendants', async () => {
	const directory = await mkdtemp(path.join(tmpdir(), 'fixture successful process tree-'));
	try {
		const started = path.join(directory, 'started');
		const escaped = path.join(directory, 'escaped');
		const descendant = `require('node:fs').writeFileSync(${JSON.stringify(started)}, 'ready'); setTimeout(() => require('node:fs').writeFileSync(${JSON.stringify(escaped)}, 'escaped'), 1500);`;
		const script = `const child = require('node:child_process').spawn(process.execPath, ['-e', ${JSON.stringify(descendant)}], {stdio: 'ignore'}); child.unref(); const timer = setInterval(() => { if (require('node:fs').existsSync(${JSON.stringify(started)})) { clearInterval(timer); process.exit(0); } }, 10);`;
		assert.equal(
			await execute(process.execPath, ['-e', script], {
				cwd: directory,
				env: process.env,
				timeout: 5000,
			}),
			'',
		);
		assert.equal(await readFile(started, 'utf8'), 'ready');
		await new Promise((resolve) => setTimeout(resolve, 1700));
		await assert.rejects(lstat(escaped), { code: 'ENOENT' });
	} finally {
		await rm(directory, { recursive: true, force: true });
	}
});

test('deadline and output-budget termination stop descendants, not only the top child', async () => {
	const directory = await mkdtemp(path.join(tmpdir(), 'fixture process tree with spaces-'));
	try {
		for (const reason of ['deadline', 'budget']) {
			const started = path.join(directory, `${reason}-started`);
			const escaped = path.join(directory, `${reason}-escaped`);
			const descendant = `require('node:fs').writeFileSync(${JSON.stringify(started)}, 'ready'); setTimeout(() => require('node:fs').writeFileSync(${JSON.stringify(escaped)}, 'escaped'), 1500);`;
			const script = `require('node:child_process').spawn(process.execPath, ['-e', ${JSON.stringify(descendant)}], {stdio: 'ignore'}); const timer = setInterval(() => { if (require('node:fs').existsSync(${JSON.stringify(started)})) { clearInterval(timer); ${reason === 'budget' ? 'console.log("x".repeat(2048));' : ''} } }, 10); setInterval(() => {}, 1000);`;
			await assert.rejects(
				execute(process.execPath, ['-e', script], {
					cwd: directory,
					env: process.env,
					timeout: reason === 'deadline' ? 700 : 5000,
					budget: reason === 'budget' ? 128 : 4096,
				}),
				new RegExp(reason),
			);
			assert.equal(await readFile(started, 'utf8'), 'ready');
			await new Promise((resolve) => setTimeout(resolve, 1700));
			await assert.rejects(lstat(escaped), { code: 'ENOENT' });
		}
	} finally {
		await rm(directory, { recursive: true, force: true });
	}
});

test('child deadlines terminate a stalled process instead of reporting success', async () => {
	const cwd = path.dirname(fileURLToPath(import.meta.url));
	await assert.rejects(
		execute(process.execPath, ['-e', 'setInterval(()=>{},1000)'], {
			cwd,
			env: process.env,
			timeout: 100,
		}),
		/deadline/,
	);
});
