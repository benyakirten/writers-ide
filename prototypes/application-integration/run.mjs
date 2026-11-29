import { spawn, execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { performance } from 'node:perf_hooks';
import { createHash, randomBytes } from 'node:crypto';
import { mkdir, readFile, realpath, rm, writeFile, lstat } from 'node:fs/promises';
import { platform, release, arch } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import {
	EnvironmentUnavailable,
	platformPlan,
	nativeParentPath,
	requireFile,
	findTool,
	pnpmInvocation,
	selectDeb,
	windowsEnvironmentProbe,
	copyLauncher,
	parseEnvironmentProbe,
	requireAvailableEnvironment,
} from './platform.mjs';

const root = fileURLToPath(new URL('.', import.meta.url));
const defaultTarget = path.join(root, 'src-tauri/target');
let launcherSnapshot;
const execFileAsync = promisify(execFile);

async function snapshotLauncher(artifacts) {
	return copyLauncher(platformPlan('win32', defaultTarget).launcher, artifacts);
}

async function getLauncher() {
	launcherSnapshot ??= (async () => {
		// Standalone execute() callers (including tests) also use a private copy.
		const artifacts = path.join(root, 'reports', randomBytes(16).toString('hex'), 'artifacts');
		await mkdir(artifacts, { recursive: true });
		return snapshotLauncher(artifacts);
	})();
	return launcherSnapshot;
}

async function awaitGroupCleanup(group) {
	const deadline = performance.now() + 5000;
	let ps;
	while (performance.now() < deadline) {
		try {
			process.kill(-group, 0);
		} catch (error) {
			if (error.code === 'ESRCH') {
				return;
			}
			// Reparented zombies can make kill(0) return EPERM on macOS.
			// Inspect their states below; an unkillable live member still fails.
			if (error.code !== 'EPERM') {
				throw error;
			}
		}
		ps ??= await findTool('ps');
		const { stdout } = await execFileAsync(ps, ['-A', '-o', 'pid=,pgid=,stat='], {
			timeout: 1000,
			maxBuffer: 4 * 1024 * 1024,
			shell: false,
		});
		const lines = stdout.trim().split(/\r?\n/);
		const processes = lines.map((line) => line.trim().split(/\s+/));
		const members = processes.filter((fields) => Number(fields[1]) === group);
		// Linux init may retain orphan zombies. They cannot run or retain open files.
		if (members.every((fields) => /^[ZX]/.test(fields[2]))) {
			return;
		}
		await new Promise((resolve) => setTimeout(resolve, 25));
	}
	throw new Error('Process group cleanup deadline exceeded');
}
const resultMarker = 'APPLICATION_INTEGRATION_RESULT ';
const ownerMarker = '.application-integration-owner.json';
export const requiredStages = Object.freeze([
	'strict-schema3-owned-startup',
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
	const outputLines = output.split(/\r?\n/);
	const lines = outputLines.filter((line) => line.startsWith(resultMarker));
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
		report.fixture?.preseededSchema !== 3 ||
		!Array.isArray(report.nativeStages) ||
		report.nativeStages.length > 128 ||
		!report.nativeStages.every((stage) => typeof stage.name === 'string' && stage.ok === true)
	) {
		throw new Error('Native campaign failed or completion evidence is incomplete');
	}
	const stageNames = report.nativeStages.map((stage) => stage.name);
	const stages = new Set(stageNames);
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
	const outputLines = output.split(/\r?\n/);
	const lines = outputLines.filter((line) => line.startsWith(resultMarker));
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
	const stageNames = report.nativeStages.map((stage) => stage.name);
	const stages = new Set(stageNames);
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
	return scenario === 'current' ? 3 : scenario === 'unknown' ? 4 : 1;
}

export function parseUpgradeReport(output, runId, scenario) {
	const outputLines = output.split(/\r?\n/);
	const lines = outputLines.filter((line) => line.startsWith(resultMarker));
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
	const stageNames = report.nativeStages.map((stage) => stage.name);
	const stages = new Set(stageNames);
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
		proof.sourceSchemaAfter !== (ready ? 3 : upgradeSourceSchema(scenario)) ||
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
			? 'registry recovery required: unsupported registry schema version 4'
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
	const args = [
		'--parent',
		nativeParentPath(parent),
		'--run-id',
		runId,
		'--upgrade-scenario',
		scenario,
	];
	const seedOutput = await executeChild(seedExecutable, args, {
		cwd: root,
		env,
		log: path.join(runDirectory, 'seed.log'),
	});
	const seedLines = seedOutput.split(/\r?\n/);
	const lines = seedLines.filter((line) => line.startsWith('APPLICATION_INTEGRATION_SEED '));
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
	const outputLines = output.split(/\r?\n/);
	const resultLine = outputLines.find((line) => line.startsWith(resultMarker));
	const stdoutText = resultLine.slice(resultMarker.length);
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
	{ cwd, env, timeout = 120_000, budget = 256 * 1024, log, expectedCode = 0, stdoutOnly = false },
) {
	const windows = platform() === 'win32';
	if (windows && stdoutOnly) {
		throw new Error(
			'stdoutOnly capture is POSIX-only; the Windows launcher combines child streams',
		);
	}
	let executable = command;
	let childArgs = args;
	if (windows) {
		executable = (await getLauncher()).executable;
		const resolved = await findTool(command, { env, cwd });
		childArgs = [
			'--timeout-ms',
			String(timeout),
			'--budget-bytes',
			String(budget),
			'--',
			resolved,
			...args,
		];
	}
	const output = await new Promise((resolve, reject) => {
		const child = spawn(executable, childArgs, {
			cwd,
			env,
			shell: false,
			detached: !windows,
			stdio: ['ignore', 'pipe', 'pipe'],
		});
		const chunks = [];
		const stdoutChunks = [];
		let bytes = 0;
		let failure;
		const diagnostics = [];
		let groupStopped = false;
		let cleanup = Promise.resolve();
		let closeTimer;
		function terminate() {
			if (child.pid && !groupStopped) {
				groupStopped = true;
				try {
					if (windows) {
						// Closing the launcher's non-inherited job handle kills every descendant.
						child.kill('SIGKILL');
					} else {
						process.kill(-child.pid, 'SIGKILL');
					}
				} catch (error) {
					if (error.code !== 'ESRCH') {
						failure = `${failure ?? 'Process cleanup failed'}; termination failed: ${error.message}`;
					}
				}
			}
		}
		function stop(reason) {
			failure ??= reason;
			terminate();
		}
		// The launcher owns the Windows deadline and five-second cleanup grace.
		// This later watchdog only handles a wedged supervisor, not normal cleanup.
		const timer = setTimeout(
			() => stop('Child deadline exceeded'),
			timeout + (windows ? 10_000 : 0),
		);
		function collect(chunk, isStdout) {
			if (bytes + chunk.length > budget) {
				stop('Child output budget exceeded');
				return;
			}
			bytes += chunk.length;
			chunks.push(chunk);
			if (stdoutOnly && isStdout) {
				stdoutChunks.push(chunk);
			}
			process.stdout.write(chunk);
		}
		child.stdout.on('data', (chunk) => collect(chunk, true));
		child.stderr.on('data', (chunk) => {
			if (windows) {
				const diagnosticBytes = diagnostics.reduce((total, value) => total + value.length, 0);
				if (diagnosticBytes + chunk.length > 4096) {
					stop('Launcher diagnostic budget exceeded');
					return;
				}
				diagnostics.push(chunk);
				process.stdout.write(chunk);
			} else {
				collect(chunk, false);
			}
		});
		child.once('error', (error) => {
			clearTimeout(timer);
			reject(error);
		});
		child.once('exit', () => {
			clearTimeout(timer);
			if (!windows) {
				// Signal immediately while the isolated group identity is still known.
				// Never signal this numeric group again after observing its disappearance.
				terminate();
				cleanup = awaitGroupCleanup(child.pid).catch((error) => {
					failure = `${failure ?? 'Process cleanup failed'}; ${error.message}`;
				});
			}
			closeTimer = setTimeout(() => {
				failure ??= 'Child output closure deadline exceeded';
				child.stdout.destroy();
				child.stderr.destroy();
			}, 6500);
		});
		child.once('close', async (code, signal) => {
			clearTimeout(timer);
			clearTimeout(closeTimer);
			await cleanup;
			const diagnostic = Buffer.concat(diagnostics).toString('utf8');
			if (windows && (code === 125 || diagnostic.length > 0)) {
				failure ??= `Windows launcher failed: ${diagnostic || 'missing WRITERS_IDE_PROCESS_LAUNCHER diagnostic'}`;
			}
			resolve({
				code,
				signal,
				failure,
				output: Buffer.concat([...chunks, ...diagnostics]).toString('utf8'),
				stdout: stdoutOnly ? Buffer.concat(stdoutChunks).toString('utf8') : undefined,
			});
		});
	});
	if (log) {
		await writeFile(log, output.output, { flag: 'wx' });
	}
	if (output.failure || output.code !== expectedCode || output.signal !== null) {
		throw new Error(output.failure ?? `Child failed: code=${output.code}, signal=${output.signal}`);
	}
	return stdoutOnly ? output.stdout : output.output;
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
	if (process.argv.length !== 2) {
		throw new Error('Run the packaged fixture without arguments');
	}
	const target = defaultTarget;
	const invocation = randomBytes(16).toString('hex');
	const reports = path.join(root, 'reports', invocation);
	await mkdir(reports, { recursive: true });
	const env = { ...process.env, CARGO_TARGET_DIR: target, CARGO_NET_OFFLINE: 'true' };
	const result = {
		schema: 'writers-ide.application-integration-run/1',
		ok: false,
		status: 'failed',
		invocation,
		platform: platform(),
		release: release(),
		arch: arch(),
		runs: [],
	};
	try {
		if (Number(process.versions.node.split('.')[0]) !== 26) {
			throw new EnvironmentUnavailable('The packaged fixture runner requires Node 26');
		}
		const artifacts = path.join(reports, 'artifacts');
		await mkdir(artifacts);
		const plan = platformPlan(platform(), target, artifacts);
		result.artifactKind = plan.artifactKind;
		if (plan.launcher) {
			await requireFile(
				plan.launcher,
				'Prebuilt process_launcher.exe; run cargo build --locked --bin process_launcher in the fixture src-tauri directory',
			);
			launcherSnapshot = snapshotLauncher(artifacts);
			const snapshot = await launcherSnapshot;
			result.launcher = snapshot.executable;
			result.launcherSha256 = snapshot.sha256;
		}
		const pnpm = await pnpmInvocation({ env });
		const cargo = await findTool('cargo', { env });
		let dpkg;
		if (platform() === 'linux') {
			dpkg = await findTool('dpkg-deb', { env });
			result.display = env.DISPLAY ?? null;
			await execute(cargo, ['build', '--locked', '--bin', 'environment_probe'], {
				cwd: path.join(root, 'src-tauri'),
				env,
				timeout: 120_000,
				budget: 1024 * 1024,
				log: path.join(reports, 'environment-build.log'),
			});
			result.environment = parseEnvironmentProbe(
				await execute(path.join(target, 'debug/environment_probe'), [], {
					cwd: root,
					env,
					timeout: 30_000,
					log: path.join(reports, 'environment.log'),
					stdoutOnly: true,
				}),
				'linux',
			);
			requireAvailableEnvironment(result.environment);
		}
		if (platform() === 'win32') {
			const powershell = await findTool('powershell', { env });
			result.environment = parseEnvironmentProbe(
				(
					await execute(
						powershell,
						['-NoLogo', '-NoProfile', '-NonInteractive', '-Command', windowsEnvironmentProbe],
						{ cwd: root, env, timeout: 30_000, log: path.join(reports, 'environment.log') },
					)
				).trim(),
				'win32',
			);
			requireAvailableEnvironment(result.environment);
		}
		result.toolchain = {
			node: process.version,
			nodeExecutable: process.execPath,
			pnpmCli: pnpm.cli,
			pnpmCliSha256: createHash('sha256')
				.update(await readFile(pnpm.cli))
				.digest('hex'),
			pnpm: (await execute(pnpm.command, [...pnpm.prefix, '--version'], { cwd: root, env })).trim(),
			cargo: (await execute(cargo, ['--version'], { cwd: root, env })).trim(),
			rustc: (
				await execute(await findTool('rustc', { env }), ['--version', '--verbose'], {
					cwd: root,
					env,
				})
			).trim(),
		};
		await execute(pnpm.command, [...pnpm.prefix, ...plan.buildArgs], {
			cwd: root,
			env,
			timeout: 600_000,
			budget: 4 * 1024 * 1024,
			log: path.join(reports, 'build.log'),
		});
		await execute(cargo, ['build', '--locked', '--bin', 'seed'], {
			cwd: path.join(root, 'src-tauri'),
			env,
			timeout: 120_000,
			budget: 1024 * 1024,
			log: path.join(reports, 'seed-build.log'),
		});
		if (dpkg) {
			const deb = await selectDeb(plan.bundleDirectory);
			result.artifact = deb;
			result.artifactSha256 = createHash('sha256')
				.update(await readFile(deb))
				.digest('hex');
			await execute(dpkg, ['--extract', deb, plan.appDir], {
				cwd: root,
				env,
				timeout: 120_000,
				log: path.join(reports, 'extract.log'),
			});
		}
		const executable = await requireFile(plan.executable, 'Built fixture executable');
		result.executable = executable;
		const seedExecutable = await requireFile(plan.seed, 'Built seed executable');
		result.executableSha256 = createHash('sha256')
			.update(await readFile(executable))
			.digest('hex');
		result.seedSha256 = createHash('sha256')
			.update(await readFile(seedExecutable))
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
							seedExecutable,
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
				const args = ['--parent', nativeParentPath(parent), '--run-id', runId];
				const seedOutput = await execute(seedExecutable, args, {
					cwd: root,
					env,
					log: path.join(runDirectory, 'seed.log'),
				});
				const seedLines = seedOutput.trim().split(/\r?\n/);
				const seedLine = seedLines.filter((line) =>
					line.startsWith('APPLICATION_INTEGRATION_SEED '),
				);
				if (seedLine.length !== 1) {
					throw new Error('Missing seed completion');
				}
				const seed = JSON.parse(seedLine[0].slice('APPLICATION_INTEGRATION_SEED '.length));
				if (
					seed.runId !== runId ||
					seed.schema !== 3 ||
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
				console.error(`Campaign ${name} failed: ${run.error}`);
			}
		}
		result.ok = result.runs.length === campaigns.length && result.runs.every((run) => run.ok);
		result.status = result.ok ? 'passed' : 'failed';
	} catch (error) {
		result.status = error instanceof EnvironmentUnavailable ? 'unavailable' : 'failed';
		result.error = error.message;
		console.error(`Packaged fixture ${result.status}: ${result.error}`);
	} finally {
		await writeFile(path.join(reports, 'result.json'), JSON.stringify(result, null, 2) + '\n', {
			flag: 'wx',
		});
		console.log(`Packaged fixture ${result.status}: ${path.join(reports, 'result.json')}`);
		process.exitCode = result.ok ? 0 : 1;
	}
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	main().catch((error) => {
		console.error(error.message);
		process.exitCode = 1;
	});
}
