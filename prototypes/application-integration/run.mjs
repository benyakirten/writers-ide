import { spawn } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { mkdir, readFile, realpath, rm, writeFile, lstat } from 'node:fs/promises';
import { platform, release, arch } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('.', import.meta.url));
const resultMarker = 'APPLICATION_INTEGRATION_RESULT ';
const ownerMarker = '.application-integration-owner.json';
export const requiredStages = Object.freeze([
	'strict-schema2-owned-startup',
	'native-inert-resource-requester-policy',
	'second-process-ownership-refusal',
	'two-native-initial-acknowledgments',
	'packaged-workspace-management-invokes-denied',
	'native-admitted-save-confirmed',
	'native-identical-duplicate-not-replayed',
	'native-duplicate-payload-mismatch-denied',
	'real-stale-revision-conflict',
	'real-noop-preserves-revision',
	'two-native-saved-revision-acknowledgments',
	'controlled-cancellation-retention-observations',
	'native-frozen-workspace-lease-expires',
	'frozen-synchronous-gate-observation',
	'explicit-reattach-fresh-native-identity',
	'probe-raw-invoke-observations',
	'packaged-popup-native-denial',
	'packaged-navigation-revokes-before-denial',
	'packaged-reload-revokes-document-session',
	'packaged-reload-acknowledged-attachment-baseline',
	'packaged-explicit-detach-before-reattach',
	'packaged-label-reuse-new-lifetime',
	'packaged-delayed-old-document-ack-denied',
	'campaign-not-interrupted',
	'attachment-scheduler-joined',
	'settings-and-attachments-awaited',
	'registry-shutdown-awaited',
	'inert-resources-released',
	'real-sqlite-clean-reopen-persistence',
	'reopened-registry-shutdown-awaited',
	'native-watchdog-not-expired',
	'packaged-primary-manager-saved-settings-visible',
	'packaged-replacement-old-windows-destroyed',
	'packaged-replacement-router-swapped',
	'packaged-replacement-new-document-lifetimes',
	'packaged-replacement-captured-old-host-closed',
	'packaged-replacement-workspace-initial-acks',
	'packaged-replacement-real-frontend-hosts-ready',
	'packaged-replacement-delayed-old-requests-denied',
	'packaged-replacement-manager-zero-settings-visible',
	'replacement-attachment-scheduler-joined',
	'packaged-cross-service-explicit-reattachment',
]);

export function parseReport(output, runId, policy) {
	const lines = output.split(/\r?\n/).filter((line) => line.startsWith(resultMarker));
	if (lines.length !== 1 || Buffer.byteLength(lines[0]) > 128 * 1024) {
		throw new Error('Expected one bounded native completion report');
	}
	const report = JSON.parse(lines[0].slice(resultMarker.length));
	if (
		report.version !== 1 ||
		report.runId !== runId ||
		report.ok !== true ||
		report.cleanupComplete !== true ||
		report.fixture?.resourcePolicy !== policy ||
		report.fixture?.publicationAttempted !== false ||
		report.fixture?.preseededSchema !== 2 ||
		!Array.isArray(report.nativeStages) ||
		report.nativeStages.length > 128 ||
		!report.nativeStages.every((stage) => typeof stage.name === 'string' && stage.ok === true)
	) {
		throw new Error('Native campaign failed or completion evidence is incomplete');
	}
	const stages = new Set(report.nativeStages.map((stage) => stage.name));
	for (const name of requiredStages) {
		if (!stages.has(name)) {
			throw new Error(`Required native stage missing: ${name}`);
		}
	}
	const resourceStage =
		policy === 'strict-baseline'
			? 'packaged-strict-csp-blocks-resource-connectivity'
			: 'packaged-actual-requester-inert-resource-access';
	if (!stages.has(resourceStage)) {
		throw new Error('Missing policy-specific packaged resource check');
	}
	for (const key of ['nativeSourceSha256', 'frontendDistSha256']) {
		if (!/^[a-f0-9]{64}$/.test(report.fixture[key] ?? '')) {
			throw new Error('Missing source/build attribution');
		}
	}
	const replacement = report.fixture.replacement;
	if (
		replacement?.ok !== true ||
		replacement.frontendReattached !== true ||
		replacement.cleanupComplete !== true ||
		replacement.current?.revision !== '0' ||
		replacement.previous?.epoch === replacement.current?.epoch
	) {
		throw new Error('Missing fresh-service packaged replacement evidence');
	}
	if (policy === 'requester-denial') {
		const statuses = report.fixture.resourceRequestStatuses;
		if (
			statuses?.['workspace-a'] !== 200 ||
			statuses?.['workspace-b'] !== 200 ||
			statuses?.manager !== 403 ||
			statuses?.probe !== 403
		) {
			throw new Error('Missing positive-control and denied-resource observations');
		}
	}
	return report;
}

export const requiredShutdownStages = Object.freeze([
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
]);
const shutdownScenarios = Object.freeze(['slow', 'failure', 'active-save', 'force']);

export function parseShutdownReport(output, runId, scenario) {
	const lines = output.split(/\r?\n/).filter((line) => line.startsWith(resultMarker));
	if (lines.length !== 1 || Buffer.byteLength(lines[0]) > 128 * 1024) {
		throw new Error('Expected one bounded native shutdown report');
	}
	const report = JSON.parse(lines[0].slice(resultMarker.length));
	const forced = scenario === 'force';
	if (
		!shutdownScenarios.includes(scenario) ||
		report?.version !== 1 ||
		report.runId !== runId ||
		report.shutdownScenario !== scenario ||
		report.ok !== !forced ||
		report.cleanupComplete !== !forced ||
		report.shutdown?.version !== 1 ||
		report.shutdown.phase !== (forced ? 'forced' : 'complete') ||
		report.shutdown.failure !==
			(scenario === 'failure' ? 'Simulated native finalization failure' : null) ||
		report.fixture?.publicationAttempted !== false ||
		!Array.isArray(report.nativeStages) ||
		report.nativeStages.length > 128 ||
		!report.nativeStages.every(
			(stage) => stage !== null && typeof stage.name === 'string' && stage.ok === true,
		)
	) {
		throw new Error('Native shutdown outcome failed or completion evidence is incomplete');
	}
	for (const key of ['nativeSourceSha256', 'frontendDistSha256']) {
		if (typeof report.fixture[key] !== 'string' || !/^[a-f0-9]{64}$/.test(report.fixture[key])) {
			throw new Error('Missing shutdown source/build attribution');
		}
	}
	const required = [
		...requiredShutdownStages,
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
	];
	const stages = new Set(report.nativeStages.map((stage) => stage.name));
	for (const name of required) {
		if (!stages.has(name)) {
			throw new Error(`Required native shutdown stage missing: ${name}`);
		}
	}
	return report;
}

export const upgradeScenarios = Object.freeze([
	'upgrade',
	'current',
	'unknown',
	'occupied',
	'count-full',
	'bytes-full',
]);
const upgradeCommonStages = [
	'upgrade-common-records-preserved',
	'upgrade-schema-version',
	'upgrade-retained-evidence-preserved',
	'upgrade-backup-bounds',
	'upgrade-backup-evidence',
	'upgrade-awaited-cleanup',
];
const upgradeReadyStages = [
	'upgrade-selected-owned-startup',
	'upgrade-authoritative-settings',
	'upgrade-packaged-manager-workspaces-ready',
	'upgrade-clean-reopen-settings-preserved',
];
const upgradeRefusalStages = [
	'upgrade-expected-refusal',
	'upgrade-no-ready-service-on-refusal',
	'upgrade-ownership-retained-through-cleanup',
	'upgrade-ownership-retained-after-cleanup',
];
function upgradeReady(scenario) {
	return scenario === 'upgrade' || scenario === 'current';
}
function upgradeSourceSchema(scenario) {
	return scenario === 'current' ? 2 : scenario === 'unknown' ? 3 : 1;
}

export function parseUpgradeReport(output, runId, scenario) {
	const lines = output.split(/\r?\n/).filter((line) => line.startsWith(resultMarker));
	if (lines.length !== 1 || Buffer.byteLength(lines[0]) > 128 * 1024) {
		throw new Error('Expected one bounded native upgrade report');
	}
	const report = JSON.parse(lines[0].slice(resultMarker.length));
	const ready = upgradeReady(scenario);
	if (
		!upgradeScenarios.includes(scenario) ||
		report?.version !== 1 ||
		report.runId !== runId ||
		report.upgradeScenario !== scenario ||
		report.ok !== ready ||
		report.startupOutcome !== (ready ? 'ready' : 'refused') ||
		report.cleanupComplete !== true ||
		report.fixture?.publicationAttempted !== false ||
		!Array.isArray(report.nativeStages) ||
		report.nativeStages.length > 128 ||
		!report.nativeStages.every(
			(stage) => stage !== null && typeof stage.name === 'string' && stage.ok === true,
		)
	) {
		throw new Error('Native upgrade outcome failed or completion evidence is incomplete');
	}
	for (const key of ['nativeSourceSha256', 'frontendDistSha256']) {
		if (typeof report.fixture[key] !== 'string' || !/^[a-f0-9]{64}$/.test(report.fixture[key])) {
			throw new Error('Missing upgrade source/build attribution');
		}
	}
	const stages = new Set(report.nativeStages.map((stage) => stage.name));
	for (const name of [
		...upgradeCommonStages,
		...(ready ? upgradeReadyStages : upgradeRefusalStages),
	]) {
		if (!stages.has(name)) {
			throw new Error(`Required native upgrade stage missing: ${name}`);
		}
	}
	if (!ready && upgradeReadyStages.some((name) => stages.has(name))) {
		throw new Error('Refused upgrade contains ready-service evidence');
	}
	const proof = report.upgrade;
	const counts = {
		upgrade: 1,
		current: 2,
		unknown: 0,
		occupied: 1,
		'count-full': 2,
		'bytes-full': 1,
	};
	const retainedBytes = {
		current: 16 * 1024 * 1024,
		unknown: 0,
		occupied: Buffer.byteLength('retained obstruction; never overwrite'),
		'count-full': 7,
		'bytes-full': 8 * 1024 * 1024,
	};
	if (
		proof?.sourceSchemaBefore !== upgradeSourceSchema(scenario) ||
		proof.sourceSchemaAfter !== (ready ? 2 : upgradeSourceSchema(scenario)) ||
		proof.backupCount !== counts[scenario] ||
		!Number.isSafeInteger(proof.backupBytes) ||
		(scenario === 'upgrade'
			? proof.backupBytes <= 0 || proof.backupBytes > 8 * 1024 * 1024
			: proof.backupBytes !== retainedBytes[scenario]) ||
		proof.maxBackupCount !== 2 ||
		proof.maxDatabaseBytes !== 8 * 1024 * 1024 ||
		proof.maxEvidenceBytes !== 16 * 1024 * 1024 ||
		proof.auxiliaryReservationBytes !== 512 * 1024 ||
		proof.commonRecordsPreserved !== true ||
		proof.retainedEvidencePreserved !== true ||
		proof.backupValidated !== true
	) {
		throw new Error('Invalid upgrade schema, backup or preservation evidence');
	}
	const expectedRefusalKind = ready
		? null
		: scenario === 'unknown'
			? 'unsupported-schema'
			: scenario === 'occupied'
				? 'occupied-evidence'
				: 'evidence-capacity';
	const expectedRefusalReason = ready
		? null
		: scenario === 'unknown'
			? 'registry recovery required: unsupported registry schema version 3'
			: scenario === 'occupied'
				? 'registry limit exceeded: upgrade backup refused: unknown attempt output'
				: 'registry limit exceeded: upgrade backup refused: backup evidence reservation does not fit';
	if (proof.refusalKind !== expectedRefusalKind || proof.refusalReason !== expectedRefusalReason) {
		throw new Error('Invalid upgrade refusal kind or reason');
	}
	const expectedSettings = ready
		? {
				revision: scenario === 'current' ? '3' : '0',
				limits: {
					payload: { maxBytes: 8_388_608, maxDepth: 64, maxEntries: 100_000 },
					maxComponentBytes: 33_554_432,
					maxWindowBytes: 134_217_728,
					maxCallerPending: scenario === 'current' ? 9 : 32,
					maxProviderPending: 64,
					maxWindowPending: 256,
				},
			}
		: null;
	if (!sameJson(proof.settings, expectedSettings)) {
		throw new Error('Invalid upgrade authoritative settings evidence');
	}
	return report;
}

function sameJson(left, right) {
	if (left === right) {
		return true;
	}
	if (!left || !right || typeof left !== 'object' || typeof right !== 'object') {
		return false;
	}
	const keys = Object.keys(left);
	return (
		keys.length === Object.keys(right).length &&
		keys.every((key) => Object.hasOwn(right, key) && sameJson(left[key], right[key]))
	);
}

export async function executeUpgradeCampaign({
	executable,
	seedExecutable,
	parent,
	runId,
	scenario,
	runDirectory,
	env,
	executeChild = execute,
}) {
	if (!upgradeScenarios.includes(scenario)) {
		throw new Error('Unknown upgrade scenario');
	}
	const args = ['--parent', parent, '--run-id', runId, '--upgrade-scenario', scenario];
	const seedOutput = await executeChild(seedExecutable, args, {
		cwd: root,
		env,
		log: path.join(runDirectory, 'seed.log'),
	});
	const lines = seedOutput
		.split(/\r?\n/)
		.filter((line) => line.startsWith('APPLICATION_INTEGRATION_SEED '));
	if (lines.length !== 1 || Buffer.byteLength(lines[0]) > 128 * 1024) {
		throw new Error('Expected one bounded upgrade seed completion');
	}
	const seed = JSON.parse(lines[0].slice('APPLICATION_INTEGRATION_SEED '.length));
	if (
		seed?.version !== 1 ||
		seed.runId !== runId ||
		seed.upgradeScenario !== scenario ||
		seed.schema !== upgradeSourceSchema(scenario) ||
		seed.closed !== true ||
		seed.preseeded !== true ||
		seed.publicationAttempted !== false
	) {
		throw new Error('Invalid upgrade seed evidence');
	}
	const ready = upgradeReady(scenario);
	const output = await executeChild(executable, args, {
		cwd: root,
		env,
		timeout: 120_000,
		log: path.join(runDirectory, 'packaged.log'),
		expectedCode: ready ? 0 : 1,
	});
	const report = parseUpgradeReport(output, runId, scenario);
	const filename = path.join(parent, 'native-result.json');
	const metadata = await lstat(filename);
	if (!metadata.isFile() || metadata.isSymbolicLink() || metadata.size > 128 * 1024) {
		throw new Error('Invalid retained upgrade report file');
	}
	const nativeText = await readFile(filename, 'utf8');
	const stdoutText = output
		.split(/\r?\n/)
		.find((line) => line.startsWith(resultMarker))
		.slice(resultMarker.length);
	if (nativeText !== stdoutText) {
		throw new Error('Native retained report differs from stdout report');
	}
	await writeFile(path.join(runDirectory, 'native-result.json'), nativeText, { flag: 'wx' });
	if (ready) {
		await verifyOwnership(parent, runId);
		await rm(parent, { recursive: true });
	}
	return { report, expectedRefusal: !ready, scratchRetained: !ready };
}

export async function execute(
	command,
	args,
	{ cwd, env, timeout = 120_000, budget = 256 * 1024, log, expectedCode = 0 },
) {
	const output = await new Promise((resolve, reject) => {
		const child = spawn(command, args, {
			cwd,
			env,
			detached: true,
			stdio: ['ignore', 'pipe', 'pipe'],
		});
		const chunks = [];
		let bytes = 0;
		let failure;
		function stop(reason) {
			failure ??= reason;
			if (child.pid) {
				try {
					process.kill(-child.pid, 'SIGKILL');
				} catch (error) {
					if (error.code !== 'ESRCH') {
						failure += `; termination failed: ${error.message}`;
					}
				}
			}
		}
		const timer = setTimeout(() => stop('Child deadline exceeded'), timeout);
		function collect(chunk) {
			if (bytes + chunk.length > budget) {
				stop('Child output budget exceeded');
				return;
			}
			bytes += chunk.length;
			chunks.push(chunk);
			process.stdout.write(chunk);
		}
		child.stdout.on('data', collect);
		child.stderr.on('data', collect);
		child.once('error', (error) => {
			clearTimeout(timer);
			reject(error);
		});
		child.once('close', (code, signal) => {
			clearTimeout(timer);
			resolve({ code, signal, failure, output: Buffer.concat(chunks).toString('utf8') });
		});
	});
	if (log) {
		await writeFile(log, output.output, { flag: 'wx' });
	}
	if (output.failure || output.code !== expectedCode || output.signal !== null) {
		throw new Error(output.failure ?? `Child failed: code=${output.code}, signal=${output.signal}`);
	}
	return output.output;
}

export async function verifyOwnership(parent, runId) {
	if (!/^[a-f0-9]{32}$/.test(runId)) {
		throw new Error('Invalid cleanup run ID');
	}
	const metadata = await lstat(parent);
	if (!metadata.isDirectory() || metadata.isSymbolicLink() || (await realpath(parent)) !== parent) {
		throw new Error('Cleanup parent is not a canonical owned directory');
	}
	const marker = path.join(parent, ownerMarker);
	const stat = await lstat(marker);
	if (!stat.isFile() || stat.isSymbolicLink() || stat.size > 256) {
		throw new Error('Invalid cleanup ownership marker');
	}
	const value = JSON.parse(await readFile(marker, 'utf8'));
	if (
		Object.keys(value).sort().join(',') !== 'runId,schema' ||
		value.schema !== 1 ||
		value.runId !== runId
	) {
		throw new Error('Cleanup ownership marker mismatch');
	}
}

async function main() {
	if (process.argv.length !== 2 || platform() !== 'darwin') {
		throw new Error(
			'Run without arguments on macOS; other packaged platforms are not validated by this runner',
		);
	}
	const target = path.join(root, 'src-tauri/target');
	const invocation = randomBytes(16).toString('hex');
	const reports = path.join(root, 'reports', invocation);
	await mkdir(reports, { recursive: true });
	const env = { ...process.env, CARGO_TARGET_DIR: target, CARGO_NET_OFFLINE: 'true' };
	const result = {
		schema: 'writers-ide.application-integration-run/1',
		ok: false,
		invocation,
		platform: platform(),
		release: release(),
		arch: arch(),
		runs: [],
	};
	try {
		await execute(
			'pnpm',
			['exec', 'tauri', 'build', '--debug', '--bundles', 'app', '--no-sign', '--ci'],
			{
				cwd: root,
				env,
				timeout: 600_000,
				budget: 4 * 1024 * 1024,
				log: path.join(reports, 'build.log'),
			},
		);
		await execute('cargo', ['build', '--locked', '--bin', 'seed'], {
			cwd: path.join(root, 'src-tauri'),
			env,
			timeout: 120_000,
			budget: 1024 * 1024,
			log: path.join(reports, 'seed-build.log'),
		});
		const executable = path.join(
			target,
			'debug/bundle/macos/Application Integration Fixture.app/Contents/MacOS/application-integration-fixture',
		);
		result.executableSha256 = createHash('sha256')
			.update(await readFile(executable))
			.digest('hex');
		result.seedSha256 = createHash('sha256')
			.update(await readFile(path.join(target, 'debug/seed')))
			.digest('hex');
		const campaigns = [
			...['strict-baseline', 'requester-denial'].map((policy) => ({ name: policy, policy })),
			...shutdownScenarios.map((scenario) => ({ name: `shutdown-${scenario}`, scenario })),
			...upgradeScenarios.map((upgradeScenario) => ({
				name: `upgrade-${upgradeScenario}`,
				upgradeScenario,
			})),
		];
		for (const { name, policy, scenario, upgradeScenario } of campaigns) {
			const runId = randomBytes(16).toString('hex');
			const runDirectory = path.join(reports, name);
			await mkdir(path.join(runDirectory, 'scratch'), { recursive: true });
			const parent = await realpath(path.join(runDirectory, 'scratch'));
			await writeFile(path.join(parent, ownerMarker), JSON.stringify({ schema: 1, runId }), {
				flag: 'wx',
			});
			const run = {
				runId,
				...(upgradeScenario
					? { upgradeScenario, expectedRefusal: !upgradeReady(upgradeScenario) }
					: scenario
						? { scenario, expectedForcedExit: scenario === 'force' }
						: { policy }),
				ok: false,
				scratchRetained: true,
			};
			result.runs.push(run);
			try {
				if (upgradeScenario) {
					Object.assign(
						run,
						await executeUpgradeCampaign({
							executable,
							seedExecutable: path.join(target, 'debug/seed'),
							parent,
							runId,
							scenario: upgradeScenario,
							runDirectory,
							env,
						}),
					);
					run.ok = true;
					continue;
				}
				const args = ['--parent', parent, '--run-id', runId];
				const seedOutput = await execute(path.join(target, 'debug/seed'), args, {
					cwd: root,
					env,
					log: path.join(runDirectory, 'seed.log'),
				});
				const seedLine = seedOutput
					.trim()
					.split(/\r?\n/)
					.filter((line) => line.startsWith('APPLICATION_INTEGRATION_SEED '));
				if (seedLine.length !== 1) {
					throw new Error('Missing seed completion');
				}
				const seed = JSON.parse(seedLine[0].slice('APPLICATION_INTEGRATION_SEED '.length));
				if (
					seed.runId !== runId ||
					seed.schema !== 2 ||
					seed.closed !== true ||
					seed.preseeded !== true ||
					seed.publicationAttempted !== false
				) {
					throw new Error('Invalid preseeded-input evidence');
				}
				const output = await execute(
					executable,
					scenario
						? [...args, '--shutdown-scenario', scenario]
						: policy === 'requester-denial'
							? [...args, '--resource-denial-policy']
							: args,
					{
						cwd: root,
						env,
						timeout: 120_000,
						log: path.join(runDirectory, 'packaged.log'),
						expectedCode: scenario === 'force' ? 2 : 0,
					},
				);
				run.report = scenario
					? parseShutdownReport(output, runId, scenario)
					: parseReport(output, runId, policy);
				const nativeEvidence = JSON.parse(
					await readFile(path.join(parent, 'native-result.json'), 'utf8'),
				);
				if (JSON.stringify(nativeEvidence) !== JSON.stringify(run.report)) {
					throw new Error('Native retained report differs from stdout report');
				}
				await writeFile(
					path.join(runDirectory, 'native-result.json'),
					JSON.stringify(nativeEvidence, null, 2) + '\n',
					{ flag: 'wx' },
				);
				if (scenario !== 'force') {
					await verifyOwnership(parent, runId);
					await rm(parent, { recursive: true });
					run.scratchRetained = false;
				}
				run.ok = true;
			} catch (error) {
				run.error = error.message;
			}
		}
		result.ok = result.runs.length === campaigns.length && result.runs.every((run) => run.ok);
	} catch (error) {
		result.error = error.message;
	} finally {
		await writeFile(path.join(reports, 'result.json'), JSON.stringify(result, null, 2) + '\n', {
			flag: 'wx',
		});
		console.log(
			`Packaged fixture ${result.ok ? 'passed' : 'failed'}: ${path.join(reports, 'result.json')}`,
		);
		process.exitCode = result.ok ? 0 : 1;
	}
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	main().catch((error) => {
		console.error(error.message);
		process.exitCode = 1;
	});
}
