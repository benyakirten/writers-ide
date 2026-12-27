import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { arch, cpus, release, totalmem } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

const root = fileURLToPath(new URL('../', import.meta.url));
const jumpStrategies = ['contiguous', 'windowed'];
const bulkEditStrategies = ['bulk-edit-32', 'bulk-edit-64'];
const prefix = 'manuscript-benchmark:';
const expectedCounts = {
	contiguous: [31, 0, 0],
	windowed: [4, 3, 25],
	'bulk-edit-32': [31, 0, 0, 0],
	'bulk-edit-64': [63, 0, 0, 0],
	'bulk-edit-64-no-layout': [63, 0, 0, 0],
	'chapter-add': [0, 1, 61, 1, 0],
	'branching-undo': [1, 1, 1, 1, 1, 0, 1, 1, 1, 1],
};

function run(executable, strategy, index, directory) {
	const result = spawnSync(executable, [], {
		cwd: root,
		env: { ...process.env, WIDE_MANUSCRIPT_BENCHMARK_STRATEGY: strategy },
		encoding: 'utf8',
		timeout: 45_000,
		maxBuffer: 1024 * 1024,
	});
	const log = join(directory, `${index}-${strategy}.log`);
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
				...(strategy === 'branching-undo'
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
			debug: { type: 'boolean' },
			rounds: { type: 'string', default: '3' },
		},
	});
	const workloadFlags = [
		values['bulk-edit'],
		values['chapter-add'],
		values['compare-layout'],
		values['branching-undo'],
	];
	if (workloadFlags.filter(Boolean).length > 1) {
		throw new Error(
			'--bulk-edit, --chapter-add, --compare-layout, and --branching-undo are mutually exclusive.',
		);
	}
	const rounds = Number(values.rounds);
	if (!Number.isInteger(rounds) || rounds < 1 || rounds > 12) {
		throw new Error('--rounds must be between 1 and 12.');
	}
	let strategies = jumpStrategies;
	if (values['branching-undo']) {
		strategies = ['branching-undo'];
	} else if (values['chapter-add']) {
		strategies = ['chapter-add'];
	} else if (values['bulk-edit']) {
		strategies = bulkEditStrategies;
	} else if (values['compare-layout']) {
		strategies = ['bulk-edit-64', 'bulk-edit-64-no-layout'];
	}
	const profile = values.debug ? 'debug' : 'release';
	const executable = join(
		root,
		'src-tauri',
		'target',
		profile,
		'bundle',
		'macos',
		'WIDE Manuscript Benchmark.app',
		'Contents',
		'MacOS',
		'writers-ide',
	);
	const output = join(root, 'test-results');
	mkdirSync(output, { recursive: true });
	const directory = mkdtempSync(join(output, 'manuscript-native-'));
	console.log(`Benchmark output: ${directory}`);
	const samples = [];
	for (let round = 0; round < rounds; round++) {
		const order = round % 2 === 0 ? strategies : [...strategies].reverse();
		for (const strategy of order) {
			samples.push(run(executable, strategy, round + 1, directory));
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
}

try {
	main();
} catch (error) {
	console.error(error.message);
	process.exitCode = 1;
}
