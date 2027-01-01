import { execFile, execFileSync, spawn } from 'node:child_process';
import { lstat, mkdir, mkdtemp, readdir, rename, rmdir, unlink, writeFile } from 'node:fs/promises';
import { arch, cpus, platform, release, tmpdir, totalmem } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { campaign } from './packaged-word-count-campaign.mjs';
import { reportReader } from './packaged-word-count-report.mjs';

const root = new URL('../../', import.meta.url);
const executable = fileURLToPath(
	new URL(
		'./src-tauri/target/debug/bundle/macos/Native Services Fixture.app/Contents/MacOS/native-services-fixture',
		import.meta.url,
	),
);
const execute = promisify(execFile);
const now = () => performance.now();
const watchdogMs = 75_000 + 30_000;

function environment() {
	function git(...args) {
		return execFileSync('git', ['--no-pager', '--no-optional-locks', ...args], {
			cwd: root,
			encoding: 'utf8',
			stdio: ['ignore', 'pipe', 'ignore'],
			timeout: 10000,
		}).trim();
	}
	const revision = git('rev-parse', '--verify', 'HEAD');
	if (!/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/.test(revision)) {
		throw new Error('Missing source revision');
	}
	return {
		revision,
		dirty: git('status', '--porcelain') !== '',
		profile: 'debug',
		os: `${platform()} ${release()}`,
		arch: arch(),
		cpu: cpus()[0].model,
		ramBytes: totalmem(),
	};
}

async function rss(pid) {
	const { stdout } = await execute('/bin/ps', ['-p', String(pid), '-o', 'rss='], {
		timeout: 500,
		maxBuffer: 1024,
	});
	const value = stdout.trim();
	return /^\d+$/.test(value) ? Number(value) * 1024 : null;
}

function monitor(child, memory, sample, clock) {
	let stopped = false;
	let pending = false;
	let previous;
	async function tick() {
		if (pending || stopped || !child.pid) {
			return;
		}
		pending = true;
		try {
			const bytes = await sample(child.pid);
			if (stopped || !Number.isSafeInteger(bytes) || bytes <= 0) {
				return;
			}
			const time = clock();
			if (!memory.native) {
				memory.native = { baselineBytes: bytes, maxBytes: bytes, samples: 1, maxGapUs: null };
			} else {
				const row = memory.native;
				row.samples++;
				row.maxBytes = Math.max(row.maxBytes, bytes);
				const gap = Math.round((time - previous) * 1000);
				row.maxGapUs = Math.max(row.maxGapUs ?? 0, gap);
			}
			previous = time;
		} catch {
			// A missing sample is not a zero-byte observation.
		} finally {
			pending = false;
		}
	}
	const interval = setInterval(tick, 100);
	void tick();
	return () => {
		stopped = true;
		clearInterval(interval);
	};
}

async function observe(child, trial, evidence, start, sample, clock) {
	const reader = reportReader(trial);
	const stop = monitor(child, evidence.memory, sample, clock);
	let broken = false;
	let exited = false;
	child.stdout.on('data', reader.push);
	child.stdout.on('error', () => {
		broken = true;
	});
	child.on('error', () => {
		broken = true;
	});
	child.once('exit', (code) => {
		exited = true;
		stop();
		evidence.exitCode = code;
		evidence.elapsedUs = Math.round((clock() - start) * 1000);
	});
	const timeout = setTimeout(() => {
		evidence.timedOut = true;
		if (!exited) {
			child.kill('SIGKILL');
		}
		// A descendant might still hold the pipe after the native process exits.
		child.stdout.destroy();
	}, watchdogMs);
	try {
		await new Promise((resolve) => child.once('close', resolve));
		if (!broken && !evidence.timedOut) {
			evidence.native = reader.finish();
		}
	} finally {
		clearTimeout(timeout);
		stop();
	}
}

async function cleanup(parent, original) {
	const current = await lstat(parent);
	if (!current.isDirectory() || current.dev !== original.dev || current.ino !== original.ino) {
		return null;
	}
	const entries = await readdir(parent);
	if (entries.length !== 0) {
		return false;
	}
	// Never recursively remove leftovers, even after a watchdog failure.
	await rmdir(parent);
	return true;
}

export async function runTrial(trial, { launch, sample, clock = now }) {
	if (!['idle', 'active', 'cancel'].includes(trial)) {
		throw new Error('Unknown trial');
	}
	const evidence = {
		exitCode: null,
		elapsedUs: null,
		emptyParent: null,
		native: null,
		memory: { native: null, webkit: null },
		timedOut: false,
	};
	let parent;
	let original;
	try {
		parent = await mkdtemp(join(tmpdir(), 'wide-count-'));
		original = await lstat(parent);
		const start = clock();
		const child = launch(executable, [`--measure-word-count-${trial}`], {
			cwd: root,
			stdio: ['ignore', 'pipe', 'ignore'],
			env: { ...process.env, TMPDIR: parent, TMP: parent, TEMP: parent },
		});
		await observe(child, trial, evidence, start, sample, clock);
	} catch {
		// Keep unavailable evidence null. Never forward process or filesystem errors.
		evidence.exitCode = null;
	} finally {
		if (original) {
			evidence.emptyParent = await cleanup(parent, original).catch(() => null);
		}
	}
	return evidence;
}

async function main() {
	if (platform() !== 'darwin' || process.argv.length !== 2) {
		throw new Error('Expected macOS and no arguments');
	}
	const directory = new URL('performance-results/', root);
	await mkdir(directory, { recursive: true });
	const info = await lstat(directory);
	if (!info.isDirectory()) {
		throw new Error('Invalid results directory');
	}
	const result = await campaign(environment(), (trial) =>
		runTrial(trial, { launch: spawn, sample: rss }),
	);
	const output = new URL('word-count-packaged.json', directory);
	const temporary = new URL(`.word-count-${process.pid}.tmp`, directory);
	await writeFile(temporary, JSON.stringify(result, null, 2) + '\n', { flag: 'wx', mode: 0o600 });
	try {
		await rename(temporary, output);
	} catch (error) {
		await unlink(temporary);
		throw error;
	}
	if (result.trials.some((slot) => slot.status === 'fail')) {
		process.exitCode = 1;
	}
}

if (import.meta.main) {
	try {
		await main();
	} catch {
		console.error('Packaged measurement unavailable.');
		process.exitCode = 1;
	}
}
