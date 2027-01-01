import { execFile, execFileSync, spawn } from 'node:child_process';
import { mkdtemp } from 'node:fs/promises';
import { arch, cpus, platform, release, totalmem } from 'node:os';
import { sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import { root, supervise, resultsDirectory, saveResult } from './packaged-word-count-process.mjs';
import { promisify } from 'node:util';
import { campaign, profile } from './packaged-word-count-campaign.mjs';
import { failureReader, reportReader } from './packaged-word-count-report.mjs';

const execute = promisify(execFile);
const now = () => performance.now();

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

export async function runTrial(trial, { launch, sample, clock = now, manuscript = false }) {
	if (!['idle', 'active', 'cancel'].includes(trial)) {
		throw new Error('Unknown trial');
	}
	const evidence = {
		exitCode: null,
		elapsedUs: null,
		emptyParent: null,
		native: null,
		failure: null,
		memory: { native: null, webkit: null },
		timedOut: false,
	};
	const measurement = reportReader(trial, manuscript);
	const failure = failureReader(trial, manuscript);
	const reader = {
		push(chunk) {
			measurement.push(chunk);
			failure.push(chunk);
		},
		finish(ended) {
			if (ended && Number.isSafeInteger(evidence.exitCode) && evidence.exitCode !== 0) {
				evidence.failure = failure.finish();
			}
			return measurement.finish();
		},
	};
	const workload = manuscript ? 'manuscript' : 'word-count';
	const native = await supervise(`--measure-${workload}-${trial}`, launch, reader, evidence, {
		clock,
		monitor: (child) => monitor(child, evidence.memory, sample, clock),
	});
	evidence.native = native ?? null;
	return evidence;
}

export async function runCampaign(base, metadata, options) {
	const { manuscript = false } = options;
	const prefix = manuscript ? 'word-count-manuscript-' : 'word-count-campaign-';
	const path = await mkdtemp(new URL(prefix, base));
	const directory = pathToFileURL(path + sep);
	let failure = null;
	async function run(trial) {
		const row = await runTrial(trial, options);
		failure = row.failure;
		return row;
	}
	const result = await campaign(metadata, run, manuscript);
	const failed = result.trials.find((slot) => slot.status === 'fail');
	let file = 'campaign.json';
	try {
		await saveResult(directory, file, result);
		if (failed && failure) {
			file = 'failure.json';
			await saveResult(directory, file, {
				...profile(manuscript),
				order: failed.order,
				evidence: failure,
			});
		}
	} catch {
		return { result, writeError: file };
	}
	return { result, writeError: null };
}

export function manuscriptRequested(args) {
	if (args.length === 0) {
		return false;
	}
	if (args.length === 1 && args[0] === '--manuscript') {
		return true;
	}
	throw new Error('Expected no arguments or --manuscript');
}

async function main() {
	if (platform() !== 'darwin') {
		throw new Error('Expected macOS');
	}
	const manuscript = manuscriptRequested(process.argv.slice(2));
	const directory = await resultsDirectory();
	const { result, writeError } = await runCampaign(directory, environment(), {
		launch: spawn,
		sample: rss,
		manuscript,
	});
	if (writeError) {
		console.error(`Could not write ${writeError}.`);
	}
	if (writeError || result.trials.some((slot) => slot.status === 'fail')) {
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
