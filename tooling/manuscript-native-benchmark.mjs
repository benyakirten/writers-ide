import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { arch, cpus, release, totalmem } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

const root = fileURLToPath(new URL('../', import.meta.url));
const jumpStrategies = ['contiguous', 'windowed'];
const bulkEditStrategies = ['bulk-edit-32', 'bulk-edit-64'];
const historyStrategies = ['history-git', 'history-sqlite'];
const historyCounts = [8, 2, 2, 2, 4, 0, 8, 4, 2, 2];
const prefix = 'manuscript-benchmark:';
const expectedCounts = {
	contiguous: [31, 0, 0],
	windowed: [4, 3, 25],
	'bulk-edit-32': [31, 0, 0, 0],
	'bulk-edit-64': [63, 0, 0, 0],
	'bulk-edit-64-no-layout': [63, 0, 0, 0],
	'chapter-add': [0, 1, 61, 1, 0],
	'branching-undo': [1, 1, 1, 1, 1, 0, 1, 1, 1, 1],
	'history-git': historyCounts,
	'history-sqlite': historyCounts,
};

function launchForeground(bundle, strategy, log) {
	const stdout = `${log}.stdout`;
	const stderr = `${log}.stderr`;
	writeFileSync(stdout, '');
	writeFileSync(stderr, '');
	// A foreground launch lets WebKit deliver animation frames to the benchmark window.
	const args = [
		'-n',
		'-W',
		'--env',
		`WIDE_MANUSCRIPT_BENCHMARK_STRATEGY=${strategy}`,
		'--stdout',
		stdout,
		'--stderr',
		stderr,
		'-a',
		bundle,
	];
	const result = spawnSync('/usr/bin/open', args, { encoding: 'utf8', timeout: 45_000 });
	const appOutput = readFileSync(stdout, 'utf8');
	const appErrors = readFileSync(stderr, 'utf8');
	return {
		...result,
		stdout: appOutput,
		stderr: [appErrors, result.stderr].filter(Boolean).join('\n'),
	};
}

function launchExecutable(bundle, strategy) {
	const executable = join(bundle, 'Contents', 'MacOS', 'writers-ide');
	return spawnSync(executable, [], {
		cwd: root,
		env: { ...process.env, WIDE_MANUSCRIPT_BENCHMARK_STRATEGY: strategy },
		encoding: 'utf8',
		timeout: 45_000,
		maxBuffer: 1024 * 1024,
	});
}

function run(bundle, strategy, index, directory) {
	const log = join(directory, `${index}-${strategy}.log`);
	const result = historyStrategies.includes(strategy)
		? launchForeground(bundle, strategy, log)
		: launchExecutable(bundle, strategy);
	writeFileSync(
		log,
		[result.stdout, result.stderr, result.error?.message].filter(Boolean).join('\n'),
	);
	if (result.error || result.status !== 0) {
		throw new Error(`${strategy} failed to complete. See ${log}`);
	}
	const lines = result.stdout.split('\n').filter((line) => line.startsWith(prefix));
	if (lines.length !== 1) {
		throw new Error(`${strategy} did not produce exactly one report. See ${log}`);
	}
	const report = JSON.parse(lines[0].slice(prefix.length));
	// Launch Services reports the launch status, not the child's exit code.
	if (Object.hasOwn(report, 'error')) {
		throw new Error(`${strategy} failed: ${report.error} See ${log}`);
	}
	const counts = report.phases?.map(({ reads }) => reads);
	if (report.strategy !== strategy || counts?.join() !== expectedCounts[strategy].join()) {
		throw new Error(`${strategy} returned an unexpected report. See ${log}`);
	}
	return report;
}

function range(values) {
	const low = Math.min(...values).toFixed(2);
	const high = Math.max(...values).toFixed(2);
	return low === high ? low : `${low}–${high}`;
}

function editorTimingRanges(phases) {
	const ranges = {};
	for (const key of [
		'modelApplyMs',
		'documentViewMs',
		'otherViewMs',
		'afterReadyViewMs',
		'decodeMs',
		'mountMs',
		'selectionMs',
		'mountedMs',
		'paginationMs',
		'readyMs',
		'inputProbeMs',
		'maxFrameGapMs',
	]) {
		const values = phases.map((phase) => phase[key]);
		const timings = values.filter(Number.isFinite);
		if (timings.length > 0) {
			ranges[key] = range(timings);
		}
	}
	return ranges;
}

function summarize(samples, strategies) {
	const summary = [];
	for (const strategy of strategies) {
		const matching = samples.filter((sample) => sample.strategy === strategy);
		const includeEditorTimings = !jumpStrategies.includes(strategy);
		for (const [index, phase] of matching[0].phases.entries()) {
			const phases = matching.map((sample) => sample.phases[index]);
			summary.push({
				strategy,
				phase: phase.label,
				reads: phase.reads,
				elapsedMs: range(phases.map((sample) => sample.elapsedMs)),
				...(phase.firstFrameMs === undefined
					? {}
					: { firstFrameMs: range(phases.map((sample) => sample.firstFrameMs)) }),
				...(phase.secondFrameMs === undefined
					? {}
					: { secondFrameMs: range(phases.map((sample) => sample.secondFrameMs)) }),
				invokeMs: range(phases.map((sample) => sample.invokeMs)),
				...(strategy === 'branching-undo' || historyStrategies.includes(strategy)
					? { nativeMs: range(phases.map((sample) => sample.nativeMs)) }
					: { nativeReadMs: range(phases.map((sample) => sample.nativeReadMs)) }),
				...(includeEditorTimings ? editorTimingRanges(phases) : {}),
			});
		}
	}
	return summary;
}

function main() {
	if (process.platform !== 'darwin') {
		throw new Error('The packaged manuscript benchmark requires macOS.');
	}
	const { values } = parseArgs({
		options: {
			'bulk-edit': { type: 'boolean' },
			'chapter-add': { type: 'boolean' },
			'compare-layout': { type: 'boolean' },
			'branching-undo': { type: 'boolean' },
			'compare-history': { type: 'boolean' },
			debug: { type: 'boolean' },
			rounds: { type: 'string', default: '3' },
		},
	});
	const workloadFlags = [
		values['bulk-edit'],
		values['chapter-add'],
		values['compare-layout'],
		values['branching-undo'],
		values['compare-history'],
	];
	if (workloadFlags.filter(Boolean).length > 1) {
		throw new Error(
			'--bulk-edit, --chapter-add, --compare-layout, --branching-undo, and --compare-history are mutually exclusive.',
		);
	}
	const rounds = Number(values.rounds);
	if (!Number.isInteger(rounds) || rounds < 1 || rounds > 12) {
		throw new Error('--rounds must be between 1 and 12.');
	}
	let strategies = jumpStrategies;
	if (values['compare-history']) {
		strategies = historyStrategies;
	} else if (values['branching-undo']) {
		strategies = ['branching-undo'];
	} else if (values['chapter-add']) {
		strategies = ['chapter-add'];
	} else if (values['bulk-edit']) {
		strategies = bulkEditStrategies;
	} else if (values['compare-layout']) {
		strategies = ['bulk-edit-64', 'bulk-edit-64-no-layout'];
	}
	const profile = values.debug ? 'debug' : 'release';
	const bundle = join(
		root,
		'src-tauri',
		'target',
		profile,
		'bundle',
		'macos',
		'WIDE Manuscript Benchmark.app',
	);
	const output = join(root, 'test-results');
	mkdirSync(output, { recursive: true });
	const directory = mkdtempSync(join(output, 'manuscript-native-'));
	console.log(`Benchmark output: ${directory}`);
	const samples = [];
	for (let round = 0; round < rounds; round++) {
		const order = round % 2 === 0 ? strategies : [...strategies].reverse();
		for (const strategy of order) {
			samples.push(run(bundle, strategy, round + 1, directory));
		}
	}
	if (values['compare-layout']) {
		const { selectedCharacters, viewportSize } = samples[0];
		const equivalent = samples.every(
			(sample) =>
				sample.selectedCharacters === selectedCharacters &&
				sample.viewportSize?.width === viewportSize?.width &&
				sample.viewportSize?.height === viewportSize?.height &&
				sample.paginated === (sample.strategy === 'bulk-edit-64'),
		);
		if (!viewportSize || !equivalent) {
			throw new Error(
				`The layout workloads did not use the same text and viewport. See ${directory}`,
			);
		}
	}
	if (values['compare-history']) {
		const baseline = samples[0];
		const equivalent = samples.every(
			(sample) =>
				sample.mountedChapters === 8 &&
				sample.footprint?.priorRevisions === 60 &&
				sample.footprint.retainedBytes > sample.footprint.seedBytes &&
				sample.phases.every(
					(phase, index) =>
						phase.bodyBytes === baseline.phases[index].bodyBytes &&
						(phase.reads === 0 || Number.isFinite(phase.inputProbeMs)),
				),
		);
		if (!equivalent) {
			throw new Error(`The stores did not run the same history workload. See ${directory}`);
		}
	}
	const summary = summarize(samples, strategies);
	const environment = {
		profile,
		arch: arch(),
		osRelease: release(),
		cpu: cpus()[0]?.model,
		ramBytes: totalmem(),
	};
	writeFileSync(
		join(directory, 'report.json'),
		JSON.stringify({ environment, samples, summary }, null, 2),
	);
	console.table(summary);
	if (values['compare-history']) {
		console.table(
			historyStrategies.map((strategy) => {
				const matching = samples.filter((sample) => sample.strategy === strategy);
				return {
					strategy,
					seedBytes: range(matching.map(({ footprint }) => footprint.seedBytes)),
					retainedBytes: range(matching.map(({ footprint }) => footprint.retainedBytes)),
					growthBytes: range(
						matching.map(({ footprint }) => footprint.retainedBytes - footprint.seedBytes),
					),
				};
			}),
		);
	}
}

try {
	main();
} catch (error) {
	console.error(error.message);
	process.exitCode = 1;
}
