import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { arch, cpus, release, totalmem } from 'node:os';
import { basename, join } from 'node:path';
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

function launchForeground(bundle, strategy, log, extraEnv = []) {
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
		...extraEnv.flatMap((entry) => ['--env', entry]),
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
	const report = parseReport(result, strategy, log);
	const counts = report.phases?.map(({ reads }) => reads);
	if (counts?.join() !== expectedCounts[strategy].join()) {
		throw new Error(`${strategy} returned unexpected chapter reads. See ${log}`);
	}
	return report;
}

function parseReport(result, strategy, log) {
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
	if (report.strategy !== strategy) {
		throw new Error(`${strategy} returned an unexpected report. See ${log}`);
	}
	return report;
}

function runRestart(bundle, round, logDirectory, workspace) {
	const temporary = mkdtempSync('/private/tmp/wide-git-history-restart-');
	const token = basename(temporary);
	try {
		const strategyPrefix = workspace ? 'git-history-workspace-restart' : 'git-history-restart';
		const [writer, reader] = ['write', 'read'].map((phase) => {
			const strategy = `${strategyPrefix}-${phase}`;
			const log = join(logDirectory, `${round}-${strategy}.log`);
			const result = launchForeground(bundle, strategy, log, [
				`WIDE_HISTORY_RESTART_TOKEN=${token}`,
			]);
			return parseReport(result, strategy, log);
		});
		const written = writer.retainedRevisions;
		const reopened = reader.retainedRevisions;
		const differentProcesses =
			Number.isInteger(writer.processId) &&
			Number.isInteger(reader.processId) &&
			writer.processId !== reader.processId;
		const sameHistory =
			Array.isArray(written) &&
			Array.isArray(reopened) &&
			written.length === 3 &&
			written.join() === reopened.join();
		if (
			(workspace && (writer.graphVerified !== true || reader.graphVerified !== true)) ||
			!differentProcesses ||
			!sameHistory ||
			writer.active === writer.saved ||
			reader.active !== writer.saved ||
			reader.saved !== writer.saved
		) {
			throw new Error(
				`Round ${round} did not reopen the same saved revision and branches in a new app process.`,
			);
		}
		return { writer, reader };
	} finally {
		rmSync(temporary, { recursive: true, force: true });
	}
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

function runWorkspaceScaling(bundle, directory, rounds, environment, comparison) {
	const sizes = [2, 8, 16];
	const actions = ['open', 'type', 'scroll', 'outline-jump', 'record', 'switch-branch'];
	const viewportRestart = comparison === 'viewport-restart';
	const viewportSwitch = comparison === 'viewport-switch' || viewportRestart;
	const stagedSwitch = comparison === 'staged-switch' || viewportSwitch;
	const paired = !!comparison && !viewportSwitch;
	const samples = [];
	for (let round = 0; round < rounds; round++) {
		for (let index = 0; index < sizes.length; index++) {
			const chapters = sizes[(round + index) % sizes.length];
			const modes = paired ? (round % 2 === 0 ? [false, true] : [true, false]) : [false];
			const pair = modes.map((cooperative) =>
				runScalingSample(bundle, directory, round, chapters, cooperative, actions, comparison),
			);
			if (paired) {
				verifyMatchedOpening(pair);
				if (stagedSwitch) {
					verifyMatchedSwitch(pair);
				}
				if (
					comparison === 'record' &&
					pair.every((sample) => !sample.cappedAt) &&
					pair[0].phases[1].paginationSteps !== pair[1].phases[1].paginationSteps
				) {
					throw new Error(`Record modes did different pagination work for ${chapters} chapters.`);
				}
			}
			samples.push(...pair);
		}
	}
	const groups = paired ? [false, true] : [false];
	const summary = groups.flatMap((cooperative) =>
		sizes.flatMap((chapters) => {
			const matching = samples.filter(
				(sample) =>
					sample.chapters === chapters &&
					(comparison === 'record'
						? (sample.recordMode === 'cooperative') === cooperative
						: stagedSwitch
							? (sample.stagedSwitch === 'cooperative') === cooperative
							: sample.cooperativeOpen === cooperative),
			);
			const measured = comparison ? [stagedSwitch ? 'switch-branch' : comparison] : actions;
			return measured.map((action) => {
				const attempts = matching.flatMap((sample) =>
					sample.phases.filter((phase) => phase.action === action),
				);
				const capped = attempts.filter((phase) => phase.capReached).length;
				const notRevealed = attempts.filter((phase) => phase.destinationVisible === false).length;
				const timing = (key) => {
					const values = attempts.map((phase) => phase[key]).filter(Number.isFinite);
					return values.length ? range(values) : undefined;
				};
				return {
					chapters,
					...(paired && { mode: cooperative ? 'cooperative' : 'synchronous' }),
					action,
					completed: attempts.length - capped - notRevealed,
					capped,
					notRevealed,
					skipped: rounds - attempts.length,
					actionMs: timing('actionMs'),
					frameGapMs: timing('frameGapMs'),
					reflowMs: timing('reflowMs'),
					...(stagedSwitch
						? {
								stageMs: timing('stageMs'),
								inspectMs: timing('inspectMs'),
								inspectNativeMs: timing('inspectNativeMs'),
								confirmMs: timing('confirmMs'),
								confirmNativeMs: timing('confirmNativeMs'),
							}
						: {
								applySnapshotMs: timing('applySnapshotMs'),
								invokeMs: timing('invokeMs'),
								nativeMs: timing('nativeMs'),
							}),
					...(viewportSwitch && {
						prefixPages: timing('prefixPages'),
						targetPages: timing('targetPages'),
						tailMs: range(matching.map((sample) => sample.viewportSwitch.completed.elapsedMs)),
						tailLongestStepMs: range(
							matching.map((sample) => sample.viewportSwitch.completed.longestStepMs),
						),
						cancelledOnEdit: matching.filter(
							(sample) => sample.viewportSwitch.afterEdit.status === 'cancelled',
						).length,
					}),
					...(viewportRestart && {
						restartFrom: range(
							matching.map((sample) => sample.viewportSwitch.restarted.finished.from),
						),
						restartMs: range(
							matching.map((sample) => sample.viewportSwitch.restarted.finished.elapsedMs),
						),
						editedPages: range(matching.map((sample) => sample.viewportSwitch.restarted.pages)),
					}),
					...(comparison && { steps: timing('paginationSteps') }),
					...(paired && { longestStepMs: timing('longestStepMs') }),
				};
			});
		}),
	);
	const reportFile = comparison
		? `workspace-${comparison}-comparison.json`
		: 'workspace-scaling-report.json';
	writeFileSync(
		join(directory, reportFile),
		JSON.stringify({ environment, samples, summary }, null, 2),
	);
	console.table(summary);
}

function runScalingSample(bundle, directory, round, chapters, cooperative, actions, comparison) {
	const recordMode = comparison === 'record' ? (cooperative ? 'cooperative' : 'sync') : undefined;
	const stagedSwitch =
		comparison === 'viewport-restart'
			? 'viewport-restart'
			: comparison === 'viewport-switch'
				? 'viewport'
				: comparison === 'staged-switch'
					? cooperative
						? 'cooperative'
						: 'sync'
					: undefined;
	const cooperativeOpen = !!stagedSwitch || cooperative || !!recordMode;
	const mode =
		stagedSwitch === 'viewport-restart'
			? 'viewport-restart-'
			: stagedSwitch === 'viewport'
				? 'viewport-switch-'
				: stagedSwitch
					? `staged-switch-${cooperative ? 'cooperative-' : ''}`
					: recordMode
						? `record-${recordMode}-`
						: cooperative
							? 'cooperative-'
							: '';
	const strategy = `git-workspace-scale-${mode}${chapters}`;
	const log = join(directory, `${round + 1}-${strategy}.log`);
	const result = launchForeground(bundle, strategy, log);
	const report = parseReport(result, strategy, log);
	const names = report.phases.map(({ action }) => action);
	const capIndex = report.phases.findIndex(({ capReached }) => capReached);
	const planned = stagedSwitch
		? ['open', 'switch-branch']
		: recordMode
			? ['open', 'record']
			: cooperative
				? ['open']
				: actions;
	const expected = capIndex < 0 ? planned : planned.slice(0, capIndex + 1);
	if (
		report.chapters !== chapters ||
		report.cooperativeOpen !== cooperativeOpen ||
		report.recordMode !== recordMode ||
		report.stagedSwitch !== stagedSwitch ||
		!report.corpus ||
		names.join() !== expected.join() ||
		report.cappedAt !== planned[capIndex] ||
		(stagedSwitch && report.cappedAt === 'open') ||
		((stagedSwitch === 'viewport' || stagedSwitch === 'viewport-restart') &&
			(report.viewportSwitch?.completed.status !== 'completed' ||
				report.viewportSwitch?.afterEdit.status !== 'cancelled')) ||
		(stagedSwitch === 'viewport-restart' &&
			(report.viewportSwitch?.restarted?.superseded.status !== 'cancelled' ||
				report.viewportSwitch?.restarted?.finished.status !== 'completed'))
	) {
		throw new Error(`${strategy} returned incomplete scaling data. See ${log}`);
	}
	return report;
}

function verifyMatchedOpening([first, second]) {
	const matchingInput = ['bodyBytes', 'pageWidth', 'pageHeight', 'viewportWidth', 'viewportHeight'];
	if (!first.phases[0].capReached && !second.phases[0].capReached) {
		matchingInput.push('pagesAfterOpen', 'editorElementsAfterOpen');
	}
	for (const key of matchingInput) {
		if (first.corpus[key] !== second.corpus[key]) {
			throw new Error(
				`The open strategies reported different ${key} for ${first.chapters} chapters.`,
			);
		}
	}
}

function verifyMatchedSwitch([first, second]) {
	const before = first.phases[1];
	const after = second.phases[1];
	if (
		before.paginationSteps !== after.paginationSteps ||
		before.capReached !== after.capReached ||
		before.targetPages !== after.targetPages
	) {
		throw new Error(
			`The staged-switch strategies did different pagination work for ${first.chapters} chapters.`,
		);
	}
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
			'restart-history': { type: 'boolean' },
			'restart-workspace-history': { type: 'boolean' },
			'scale-workspace': { type: 'boolean' },
			'compare-workspace-open': { type: 'boolean' },
			'compare-workspace-record': { type: 'boolean' },
			'benchmark-staged-switch': { type: 'boolean' },
			'benchmark-viewport-switch': { type: 'boolean' },
			'benchmark-viewport-restart': { type: 'boolean' },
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
		values['restart-history'],
		values['restart-workspace-history'],
		values['scale-workspace'],
		values['compare-workspace-open'],
		values['compare-workspace-record'],
		values['benchmark-staged-switch'],
		values['benchmark-viewport-switch'],
		values['benchmark-viewport-restart'],
	];
	if (workloadFlags.filter(Boolean).length > 1) {
		throw new Error(
			'--bulk-edit, --chapter-add, --compare-layout, --branching-undo, --compare-history, --restart-history, --restart-workspace-history, --scale-workspace, --compare-workspace-open, --compare-workspace-record, --benchmark-staged-switch, --benchmark-viewport-switch, and --benchmark-viewport-restart are mutually exclusive.',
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
	const environment = {
		profile,
		arch: arch(),
		osRelease: release(),
		cpu: cpus()[0]?.model,
		ramBytes: totalmem(),
	};
	const comparison = values['benchmark-viewport-restart']
		? 'viewport-restart'
		: values['benchmark-viewport-switch']
			? 'viewport-switch'
			: values['benchmark-staged-switch']
				? 'staged-switch'
				: values['compare-workspace-record']
					? 'record'
					: values['compare-workspace-open']
						? 'open'
						: undefined;
	if (values['scale-workspace'] || comparison) {
		runWorkspaceScaling(bundle, directory, rounds, environment, comparison);
		return;
	}
	const workspaceRestart = values['restart-workspace-history'] === true;
	if (values['restart-history'] || workspaceRestart) {
		const samples = Array.from({ length: rounds }, (_, round) =>
			runRestart(bundle, round + 1, directory, workspaceRestart),
		);
		writeFileSync(
			join(directory, 'restart-report.json'),
			JSON.stringify({ profile, samples }, null, 2),
		);
		console.log(
			`${rounds} restart checks passed: the new app process opened at B and revisited A, C, and B${workspaceRestart ? ' through Commit History' : ''}.`,
		);
		return;
	}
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
