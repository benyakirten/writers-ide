import { expect, test } from '@playwright/test';
import { chapters, generateBody } from '../performance/manuscript-benchmark-helpers';

const scenario = [
	['open', 'a', [0, 1, 2, 3, 4, 5, 6, 7]],
	['editB', 'b', [0, 1]],
	['undo', 'a', [0, 1]],
	['editC', 'c', [2, 3]],
	['visitB', 'b', [0, 1, 2, 3]],
	['save', 'b', []],
	['reopen', 'b', [0, 1, 2, 3, 4, 5, 6, 7]],
	['visitC', 'c', [0, 1, 2, 3]],
	['undo', 'a', [2, 3]],
	['visitB', 'b', [0, 1]],
] as const;

test('the history comparison fixture remounts eight chapters with selective body updates', async ({
	page,
}) => {
	const bodies = chapters.slice(0, 8).map(({ title }) => {
		const body = generateBody(title);
		const [explicitBreak] = body.content.splice(13, 1);
		body.content.splice(2, 0, explicitBreak);
		return body;
	});
	await page.addInitScript(
		({ scenario, bodies, chapters }) => {
			let step = 0;
			function invoke(command: string, args: { operation?: string; report?: unknown }) {
				if (command === 'manuscript_benchmark_finish') {
					Reflect.set(window, 'historyComparisonReport', args.report);
					return Promise.resolve();
				}
				if (command === 'manuscript_benchmark_history_footprint') {
					return Promise.resolve({ seedBytes: 1_000, retainedBytes: 3_000, priorRevisions: 60 });
				}
				const expected = scenario[step];
				if (
					command !== 'manuscript_benchmark_compare_history' ||
					expected?.[0] !== args.operation
				) {
					throw new Error(`Unexpected command ${command} at step ${step}.`);
				}
				step++;
				const [operation, commit, changed] = expected;
				const updates = changed.map((chapter) => {
					const body = structuredClone(bodies[chapter]);
					const heading = body.content[0].content![0];
					if ((commit === 'b' && chapter < 2) || (commit === 'c' && chapter >= 2 && chapter < 4)) {
						heading.text += ` ${commit.toUpperCase()}`;
					}
					return { chapter, body: JSON.stringify(body) };
				});
				const catalog =
					operation === 'open' || operation === 'reopen' ? JSON.stringify(chapters) : null;
				return Promise.resolve({ commit, updates, catalog, nativeMs: 0 });
			}
			Reflect.set(window, '__TAURI_INTERNALS__', { invoke });
		},
		{ scenario, bodies, chapters: chapters.map(({ title }) => title) },
	);
	await page.goto('/?case=native-branching-undo&store=sqlite');
	await page.waitForFunction(() => Reflect.get(window, 'historyComparisonReport'));
	const report = await page.evaluate(() => Reflect.get(window, 'historyComparisonReport'));
	expect(report.error).toBeUndefined();
	expect(report.mountedChapters).toBe(8);
	expect(report.phases.map(({ reads }: { reads: number }) => reads)).toEqual(
		scenario.map(([, , changed]) => changed.length),
	);
	for (const phase of report.phases.filter(({ reads }: { reads: number }) => reads > 0)) {
		expect(phase.inputProbeMs).toBeGreaterThanOrEqual(phase.mountedMs);
	}
});
