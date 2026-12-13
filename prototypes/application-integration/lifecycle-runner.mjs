import { constants } from 'node:fs';
import {
	lstat,
	realpath,
	readdir,
	mkdir,
	mkdtemp,
	open,
	readFile,
	writeFile,
	rm,
} from 'node:fs/promises';
import { randomBytes } from 'node:crypto';
import { tmpdir, platform as hostPlatform, release, arch } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
	EnvironmentUnavailable,
	platformPlan,
	nativeParentPath,
	requireFile,
	findTool,
	pnpmInvocation,
	parseEnvironmentProbe,
	requireAvailableEnvironment,
	selectDeb,
	windowsEnvironmentProbe,
} from './platform.mjs';
import {
	CATALOG,
	SMOKE_IDS,
	GATES,
	LIMITS,
	sha256,
	parseStrictJson,
	parseLifecycleSelector,
	parseLifecycleOutput,
	validateLifecycleReport,
	encodeLifecycleAggregate,
} from './lifecycle-report.mjs';

export { parseLifecycleSelector } from './lifecycle-report.mjs';
export const FIXTURE_ROOT = fileURLToPath(new URL('./', import.meta.url));
export const OWNER_MARKER = '.application-integration-owner.json';
const requiredNativeRoots = [
	'../../../src-tauri/src/plugin_management/primitives.rs',
	'../../../src-tauri/src/plugin_management/lifecycle',
	'../lifecycle-cases.json',
];
function requireCondition(condition, message) {
	if (!condition) {
		throw new Error(message);
	}
}

export async function readBoundedFile(filename, limit = LIMITS.report) {
	const metadata = await lstat(filename);
	requireCondition(
		metadata.isFile() && !metadata.isSymbolicLink() && metadata.size <= limit,
		'Unsafe or oversized evidence file',
	);
	const file = await open(filename, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
	try {
		const opened = await file.stat();
		requireCondition(
			opened.isFile() &&
				opened.size <= limit &&
				opened.ino === metadata.ino &&
				opened.dev === metadata.dev,
			'Evidence file changed during open',
		);
		const buffer = Buffer.alloc(limit + 1);
		let length = 0;
		while (length <= limit) {
			const result = await file.read(buffer, length, buffer.length - length, null);
			length += result.bytesRead;
			if (result.bytesRead === 0 || length > limit) {
				break;
			}
		}
		requireCondition(length <= limit, 'Evidence byte limit exceeded');
		return buffer.subarray(0, length);
	} finally {
		await file.close();
	}
}
export async function verifyLifecycleOwnership(parent, runId) {
	requireCondition(/^[a-f0-9]{32}$/.test(runId), 'Invalid cleanup run ID');
	const metadata = await lstat(parent);
	requireCondition(
		metadata.isDirectory() && !metadata.isSymbolicLink() && (await realpath(parent)) === parent,
		'Cleanup parent is not canonical and non-link',
	);
	const bytes = await readBoundedFile(path.join(parent, OWNER_MARKER), 256);
	const marker = parseStrictJson(bytes.toString('utf8'), 256);
	const keys = Object.keys(marker).sort().join(',');
	requireCondition(
		keys === 'runId,schema' && marker.schema === 1 && marker.runId === runId,
		'Cleanup ownership marker mismatch',
	);
}
export async function removeLifecycleScratch(parent, runId) {
	await verifyLifecycleOwnership(parent, runId);
	await rm(parent, { recursive: true });
}

// Keep literal root spellings: build.rs hashes the un-normalized PathBuf spelling.
function compareSourcePaths(left, right) {
	// Rust PathBuf::cmp compares components, not the raw path spelling. In
	// particular src/file sorts before src-tauri/file, unlike string ordering.
	const separator = process.platform === 'win32' ? /[\\/]/ : /\//;
	const leftParts = left.split(separator).filter((part) => part !== '' && part !== '.');
	const rightParts = right.split(separator).filter((part) => part !== '' && part !== '.');
	const length = Math.min(leftParts.length, rightParts.length);
	for (let index = 0; index < length; index++) {
		const a = leftParts[index];
		const b = rightParts[index];
		if (a === b) {
			continue;
		}
		if (a === '..' || b === '..') {
			return a === '..' ? -1 : 1;
		}
		return Buffer.compare(Buffer.from(a), Buffer.from(b));
	}
	return leftParts.length - rightParts.length;
}
export async function fingerprintSources(base, roots) {
	const files = [];
	async function collect(relative) {
		const absolute = path.resolve(base, relative);
		const metadata = await lstat(absolute);
		requireCondition(!metadata.isSymbolicLink(), 'Source attribution symlink refused');
		if (metadata.isDirectory()) {
			const entries = await readdir(absolute);
			for (const entry of entries) {
				await collect(`${relative}${path.sep}${entry}`);
			}
		} else {
			requireCondition(metadata.isFile(), 'Non-file attribution input refused');
			files.push(relative);
		}
	}
	for (const root of roots) {
		requireCondition(
			typeof root === 'string' && !path.isAbsolute(root),
			'Source fingerprint roots must be relative',
		);
		await collect(root);
	}
	files.sort(compareSourcePaths);
	const { createHash } = await import('node:crypto');
	const digest = createHash('sha256');
	for (const relative of files) {
		const name = Buffer.from(relative);
		const bytes = await readFile(path.resolve(base, relative));
		const nameLength = Buffer.alloc(8);
		nameLength.writeBigUInt64BE(BigInt(name.length));
		const byteLength = Buffer.alloc(8);
		byteLength.writeBigUInt64BE(BigInt(bytes.length));
		digest.update(nameLength);
		digest.update(name);
		digest.update(byteLength);
		digest.update(bytes);
	}
	return digest.digest('hex');
}
export async function calculateLifecycleSourceHashes(root = FIXTURE_ROOT) {
	const base = path.join(root, 'src-tauri');
	const build = await readFile(path.join(base, 'build.rs'), 'utf8');
	function rootsFor(name) {
		const expression = new RegExp(
			`fingerprint\\(\\s*"${name}"\\s*,\\s*&\\[([\\s\\S]*?)\\]\\s*,?\\s*\\)`,
		);
		const match = expression.exec(build);
		requireCondition(match, `Missing static ${name} fingerprint roots`);
		const literals = [...match[1].matchAll(/"([^"\\]+)"/g)];
		const remainder = match[1].replace(/"[^"\\]+"/g, '').replace(/[\s,]/g, '');
		requireCondition(
			remainder === '' && literals.length > 0,
			'Unsupported source fingerprint expression',
		);
		return literals.map((item) => item[1]);
	}
	const nativeRoots = rootsFor('FIXTURE_NATIVE_SHA256');
	for (const root of requiredNativeRoots) {
		requireCondition(nativeRoots.includes(root), `Lifecycle fingerprint input missing: ${root}`);
	}
	requireCondition(
		nativeRoots.includes('src') && nativeRoots.includes('build.rs'),
		'Fixture source attribution incomplete',
	);
	const frontendRoots = rootsFor('FIXTURE_FRONTEND_SHA256');
	requireCondition(
		frontendRoots.length === 1 && frontendRoots[0] === '../dist',
		'Unexpected frontend fingerprint roots',
	);
	return {
		nativeSourceSha256: await fingerprintSources(base, nativeRoots),
		frontendSourceSha256: await fingerprintSources(base, frontendRoots),
	};
}

export async function prepareLifecycleArtifacts({
	execute,
	prepareLauncher,
	root,
	artifacts,
	reports,
	platform,
	env,
	tools = {},
}) {
	const nodeMajor = tools.nodeMajor ?? Number(process.versions.node.split('.')[0]);
	if (nodeMajor !== 26) {
		throw new EnvironmentUnavailable('The packaged fixture runner requires Node 26');
	}
	const target = path.join(root, 'src-tauri/target');
	const buildEnv = { ...env, CARGO_TARGET_DIR: target, CARGO_NET_OFFLINE: 'true' };
	const plan = (tools.platformPlan ?? platformPlan)(platform, target, artifacts);
	const tool = (name) => (tools.findTool ?? findTool)(name, { platform, env: buildEnv, cwd: root });
	const invoke = (command, args, options = {}) =>
		execute(command, args, {
			cwd: root,
			env: buildEnv,
			timeout: 30_000,
			budget: LIMITS.output,
			...options,
		});
	const metadata = { artifactKind: plan.artifactKind, engineVersion: null, environment: null };
	if (platform === 'win32') {
		requireCondition(
			typeof prepareLauncher === 'function',
			'Windows requires parent-owned launcher preparation',
		);
		const launcher = await prepareLauncher(artifacts);
		requireCondition(
			launcher && /^[a-f0-9]{64}$/.test(launcher.sha256) && typeof launcher.executable === 'string',
			'Invalid launcher snapshot',
		);
		requireCondition(
			sha256(await readFile(launcher.executable)) === launcher.sha256,
			'Launcher snapshot hash mismatch',
		);
		metadata.launcherSha256 = launcher.sha256;
	}
	const pnpm = await (tools.pnpmInvocation ?? pnpmInvocation)({ platform, env: buildEnv });
	const cargo = await tool('cargo');
	let dpkg;
	if (platform === 'linux') {
		dpkg = await tool('dpkg-deb');
		await invoke(cargo, ['build', '--locked', '--bin', 'environment_probe'], {
			cwd: path.join(root, 'src-tauri'),
			timeout: 120_000,
			log: path.join(reports, 'environment-build.log'),
		});
		const output = await invoke(path.join(target, 'debug/environment_probe'), [], {
			stdoutOnly: true,
			log: path.join(reports, 'environment.log'),
		});
		metadata.environment = requireAvailableEnvironment(parseEnvironmentProbe(output, platform));
	} else if (platform === 'win32') {
		const powershell = await tool('powershell');
		const output = await invoke(
			powershell,
			['-NoLogo', '-NoProfile', '-NonInteractive', '-Command', windowsEnvironmentProbe],
			{ log: path.join(reports, 'environment.log') },
		);
		metadata.environment = requireAvailableEnvironment(parseEnvironmentProbe(output, platform));
	}
	metadata.toolchain = {
		node: process.version,
		pnpmCliSha256: sha256(await readFile(pnpm.cli)),
		pnpm: (await invoke(pnpm.command, [...pnpm.prefix, '--version'])).trim(),
		cargo: (await invoke(cargo, ['--version'])).trim(),
		rustc: (await invoke(await tool('rustc'), ['--version', '--verbose'])).trim(),
	};
	const git = await tool('git');
	metadata.commit = (await invoke(git, ['--no-pager', 'rev-parse', 'HEAD'])).trim();
	const dirty = await invoke(git, ['--no-pager', '--no-optional-locks', 'status', '--porcelain']);
	metadata.dirty = dirty.trim().length > 0;
	metadata.dirtyStatusSha256 = sha256(dirty);
	const applicationBuildArgs = [
		...pnpm.prefix,
		...plan.buildArgs,
		'--',
		'--bin',
		'application-integration-fixture',
	];
	await invoke(pnpm.command, applicationBuildArgs, {
		timeout: 600_000,
		log: path.join(reports, 'build.log'),
	});
	// No seed build, seeding invocation, registry service, or database access.
	if (dpkg) {
		const deb = await selectDeb(plan.bundleDirectory);
		metadata.artifactSha256 = sha256(await readFile(deb));
		await invoke(dpkg, ['--extract', deb, plan.appDir], {
			timeout: 120_000,
			log: path.join(reports, 'extract.log'),
		});
	}
	const executable = await requireFile(plan.executable, 'Built lifecycle fixture');
	const executableSha256 = sha256(await readFile(executable));
	const expectedHashes = await calculateLifecycleSourceHashes(root);
	const lock = await readFile(path.join(root, 'src-tauri/Cargo.lock'), 'utf8');
	metadata.dependencies = [
		...lock.matchAll(/\[\[package\]\]\s+name = "(tauri|wry|tao)"\s+version = "([^"]+)"/g),
	].map((item) => ({ name: item[1], version: item[2] }));
	metadata.cargoLockSha256 = sha256(lock);
	return {
		executable,
		executableSha256,
		expectedHashes,
		metadata,
		env: buildEnv,
		verifySources: () => calculateLifecycleSourceHashes(root),
	};
}

function compactError(error, paths) {
	let message = error instanceof Error ? error.message : 'Lifecycle execution failed';
	for (const location of paths) {
		if (location) {
			message = message.split(location).join('[owned-path]');
		}
	}
	return message.slice(0, 512);
}

// execute resolves only after expected-code verification AND contained process-tree
// cleanup. A rejection supplies neither proof, even if the child wrote a report.
export async function runLifecycle({
	args,
	execute,
	prepareLauncher,
	prepareArtifacts = prepareLifecycleArtifacts,
	root = FIXTURE_ROOT,
	reportBase = path.join(root, 'reports'),
	scratchBase = tmpdir(),
	platform = hostPlatform(),
	now = () => performance.now(),
	id = () => randomBytes(16).toString('hex'),
	env = process.env,
	tools,
} = {}) {
	const selector = parseLifecycleSelector(args);
	requireCondition(selector !== null, 'Lifecycle execution needs an explicit selector');
	requireCondition(typeof execute === 'function', 'Parent execute callback required');
	const invocation = id();
	requireCondition(/^[a-f0-9]{32}$/.test(invocation), 'Invalid invocation ID');
	const selected = CATALOG.variants.filter(
		(row) =>
			selector === 'all' ||
			(selector === 'smoke' ? SMOKE_IDS.includes(row.id) : row.id === selector),
	);
	const applicable = CATALOG.variants.filter((row) => row.platforms.includes(platform));
	const reports = path.join(reportBase, invocation);
	await mkdir(reportBase, { recursive: true });
	await mkdir(reports);
	const artifacts = path.join(reports, 'artifacts');
	await mkdir(artifacts);
	const result = {
		schema: 'writers-ide.bundled-lifecycle-run/1',
		invocation,
		selector,
		ok: false,
		status: 'failed',
		qualification: false,
		gates: [...GATES],
		platform,
		release: release(),
		arch: arch(),
		engineVersion: null,
		configuration: {
			display: env.DISPLAY ?? null,
			desktopBackend: platform === 'linux' ? (env.GDK_BACKEND ?? null) : null,
			softwareRendering: env.LIBGL_ALWAYS_SOFTWARE ?? null,
			timing: { ...LIMITS },
			retries: 0,
			concurrency: 1,
		},
		metadata: null,
		runs: [],
		unrunRequiredVariants: [],
		inapplicableVariants: CATALOG.variants
			.filter((row) => !row.platforms.includes(platform))
			.map((row) => row.id),
	};
	let prepared;
	let deadline;
	let stopped = false;
	let preparationError;
	try {
		if (!['darwin', 'win32', 'linux'].includes(platform)) {
			throw new EnvironmentUnavailable('Unsupported lifecycle fixture platform');
		}
		if (selected.some((row) => row.implemented && row.platforms.includes(platform))) {
			prepared = await prepareArtifacts({
				execute,
				prepareLauncher,
				root,
				artifacts,
				reports,
				platform,
				env,
				tools,
			});
			requireCondition(
				prepared && /^[a-f0-9]{64}$/.test(prepared.executableSha256),
				'Missing independent executable fingerprint',
			);
			requireCondition(
				sha256(await readFile(prepared.executable)) === prepared.executableSha256,
				'Built executable hash mismatch',
			);
			for (const key of ['nativeSourceSha256', 'frontendSourceSha256']) {
				requireCondition(
					typeof prepared.expectedHashes?.[key] === 'string' &&
						/^[a-f0-9]{64}$/.test(prepared.expectedHashes[key]),
					'Missing independent source fingerprint',
				);
			}
			result.metadata = {
				...prepared.metadata,
				executableSha256: prepared.executableSha256,
				...prepared.expectedHashes,
			};
		}
	} catch (error) {
		preparationError = error;
		stopped = true;
		result.error = compactError(error, [root, scratchBase]);
		result.status = error instanceof EnvironmentUnavailable ? 'unavailable' : 'failed';
	}
	// Artifact construction/preflight is a separate bounded step, not case time.
	const started = now();
	deadline = started + LIMITS.aggregate;
	for (const variant of selected) {
		if (!variant.platforms.includes(platform)) {
			continue;
		}
		const row = {
			id: variant.id,
			manual: variant.manual,
			implemented: variant.implemented,
			expectedDisposition: variant.expectedDisposition,
			ok: false,
			status: 'not-run',
			scratchRetained: false,
			supervisor: null,
		};
		result.runs.push(row);
		if (!variant.implemented || stopped) {
			row.reason = variant.implemented
				? 'Invocation stopped before launch'
				: 'Variant not implemented';
			continue;
		}
		let parent;
		let runId;
		let directory;
		try {
			requireCondition(now() < deadline, 'Aggregate deadline exceeded before launch');
			runId = id();
			requireCondition(
				/^[a-f0-9]{32}$/.test(runId) &&
					runId !== invocation &&
					!result.runs.some((run) => run !== row && run.runId === runId),
				'Repeated or invalid variant run ID',
			);
			row.runId = runId;
			directory = path.join(reports, variant.id);
			await mkdir(directory);
			parent = await mkdtemp(path.join(scratchBase, 'writers-ide-lifecycle-'));
			parent = await realpath(parent);
			row.scratchRetained = true;
			row.scratchName = path.basename(parent);
			await writeFile(path.join(parent, OWNER_MARKER), JSON.stringify({ schema: 1, runId }), {
				flag: 'wx',
			});
			await verifyLifecycleOwnership(parent, runId);
			requireCondition(
				sha256(await readFile(prepared.executable)) === prepared.executableSha256,
				'Executable changed after build',
			);
			if (prepared.verifySources) {
				const current = await prepared.verifySources();
				requireCondition(
					current.nativeSourceSha256 === prepared.expectedHashes.nativeSourceSha256 &&
						current.frontendSourceSha256 === prepared.expectedHashes.frontendSourceSha256,
					'Source changed after build',
				);
			}
			const remaining = Math.floor(deadline - now());
			requireCondition(remaining > 0, 'Aggregate deadline exceeded before launch');
			const timeout = Math.min(LIMITS.setup + LIMITS.armed + LIMITS.grace, remaining);
			row.supervisor = {
				expectedCode: variant.expectedDisposition === 'graceful' ? 0 : 2,
				expectedCodeVerified: false,
				processTreeCleaned: false,
				deadlineExceeded: false,
				timeoutMs: timeout,
			};
			const launched = now();
			const output = await execute(
				prepared.executable,
				[
					'--lifecycle-variant',
					variant.id,
					'--parent',
					nativeParentPath(parent, platform),
					'--run-id',
					runId,
				],
				{
					cwd: root,
					env: prepared.env ?? env,
					timeout,
					budget: LIMITS.output,
					log: path.join(directory, 'process.log'),
					expectedCode: row.supervisor.expectedCode,
				},
			);
			row.elapsedMs = Math.ceil(now() - launched);
			row.supervisor.expectedCodeVerified = true;
			row.supervisor.processTreeCleaned = true;
			row.supervisor.deadlineExceeded = now() >= deadline || row.elapsedMs > timeout;
			await verifyLifecycleOwnership(parent, runId);
			const bytes = await readBoundedFile(path.join(parent, 'report.json'));
			await writeFile(path.join(directory, 'report.json'), bytes, { flag: 'wx' });
			row.evidence = { path: `${variant.id}/report.json`, sha256: sha256(bytes) };
			const stdoutRaw = parseLifecycleOutput(output);
			requireCondition(
				bytes.equals(Buffer.from(stdoutRaw)),
				'Native file JSON differs from stdout JSON',
			);
			const report = validateLifecycleReport(stdoutRaw, {
				variant,
				platform,
				runId,
				expectedHashes: prepared.expectedHashes,
				supervisor: row.supervisor,
			});
			row.gates = report.gates;
			row.gracefulCleanupComplete = report.gracefulCleanupComplete;
			if (variant.expectedDisposition === 'graceful') {
				await removeLifecycleScratch(parent, runId);
				row.scratchRetained = false;
			} else {
				await verifyLifecycleOwnership(parent, runId);
			}
			row.ok = true;
			row.status = 'passed';
		} catch (error) {
			row.status = 'failed';
			row.error = compactError(error, [root, parent, scratchBase]);
			if (parent && directory && !row.evidence) {
				try {
					await verifyLifecycleOwnership(parent, runId);
					const bytes = await readBoundedFile(path.join(parent, 'report.json'));
					await writeFile(path.join(directory, 'report.json'), bytes, { flag: 'wx' });
					row.evidence = { path: `${variant.id}/report.json`, sha256: sha256(bytes) };
				} catch {
					// Unsafe, absent or oversized partial reports cannot be copied.
				}
			}
			stopped = true;
			// A rejected execute may still own live descendants. Never delete scratch,
			// accept its partial evidence, or start the next process in this invocation.
		}
	}
	result.elapsedMs = Math.ceil(now() - started);
	const attemptedRuns = result.runs.filter((row) => row.status !== 'not-run');
	const attemptedIds = attemptedRuns.map((row) => row.id);
	const attempted = new Set(attemptedIds);
	result.unrunRequiredVariants = applicable
		.filter((row) => !attempted.has(row.id))
		.map((row) => row.id);
	result.failedRequiredVariants = result.runs
		.filter((row) => row.status === 'failed')
		.map((row) => row.id);
	if (!preparationError) {
		result.status = result.runs.some((row) => row.status === 'failed')
			? 'failed'
			: result.runs.length === 0 || result.runs.some((row) => row.status === 'not-run')
				? 'not-run'
				: 'passed';
		result.ok = result.status === 'passed';
	}
	if (result.elapsedMs >= LIMITS.aggregate) {
		result.ok = false;
		result.status = 'failed';
		result.error = 'Aggregate deadline exceeded';
	}
	result.exitCode = result.ok ? 0 : 1;
	let encoded;
	try {
		encoded = encodeLifecycleAggregate(result);
	} catch {
		result.ok = false;
		result.status = 'failed';
		result.exitCode = 1;
		result.error = 'Aggregate capacity exceeded; oversized metadata not retained';
		result.metadata = null;
		result.configuration = { timing: { ...LIMITS }, retries: 0, concurrency: 1 };
		encoded = encodeLifecycleAggregate(result);
	}
	await writeFile(path.join(reports, 'lifecycle-aggregate.json'), encoded, { flag: 'wx' });
	return result;
}
