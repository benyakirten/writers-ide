import { expect, test, type BrowserContext, type Locator, type Page } from '@playwright/test';
import { chooseFile, mockDesktop, type Call } from '../e2e/fixtures/local-project';
import { selectTextRange } from '../e2e/fixtures/pagination-selection';

type Action = 'cut' | 'replace' | 'paste';
type FrameTiming = {
	secondFrameMs: number | null;
	visibleFrameMs: number | null;
	quietMs: number;
	longestGapMs: number;
	timedOut: boolean;
};
type Sample = FrameTiming & {
	inputMs: number;
	clipboardWriteMs: number | null;
	recordRequestMs: number;
	payloadBytes: number;
};
type Workload = { loadedChapters: number; paragraphsPerChapter: number };
const actions: readonly Action[] = ['cut', 'replace', 'paste'];
const left = 'Keep left. ';
const right = ' Keep right.';
const discard = 'Discard this.';
const commit = 'a'.repeat(40);
const recorded = 'b'.repeat(40);
const stopMs = 900;
const quietCapMs = 1_000;
const quick = process.env.WIDE_BULK_BENCHMARK_QUICK === '1';
const baselineSizes = quick ? [24] : [24, 96, 384, 768, 1_536];
const sampleCount = quick ? 1 : 2;
const wideWorkloads: Workload[] = [4, 8, 16].map((loadedChapters) => ({
	loadedChapters,
	paragraphsPerChapter: 24,
}));
if (!quick) {
	wideWorkloads.push({ loadedChapters: 16, paragraphsPerChapter: 192 });
}
const sweeps = [
	{
		name: 'two loaded chapters (single-boundary baseline)',
		workloads: baselineSizes.map((paragraphsPerChapter) => ({
			loadedChapters: 2,
			paragraphsPerChapter,
		})),
	},
	{
		name: '4, 8, or 16 loaded chapters (wide paragraph selection)',
		// Hold chapter and clipboard size fixed first, then increase both at 16 chapters.
		workloads: wideWorkloads,
	},
];

function text(value: string, bold = false) {
	return { type: 'text', ...(bold ? { marks: [{ type: 'bold' }] } : {}), text: value };
}

function paragraph(...content: ReturnType<typeof text>[]) {
	return { type: 'paragraph', content };
}

function chapter(index: number, count: number): string[] {
	const passage = 'At sunset the water shone and the boats turned toward the familiar harbor. ';
	return Array.from({ length: count }, (_, i) => {
		if (i === 0) {
			return index === 0 ? left + discard : `Opening of chapter ${index + 1}.`;
		}
		if (i === count - 1) {
			return discard + right;
		}
		return `Chapter ${index + 1}, paragraph ${i + 1}. ${passage.repeat(4).trimEnd()}`;
	});
}

function makePaste(count: number) {
	const lines = chapter(3, count * 2);
	const html = lines.map((line) => `<p><strong>${line}</strong></p>`).join('');
	const blocks = lines.map((line, index) => {
		const content = [text(line, true)];
		if (index === 0) {
			content.unshift(text(left));
		} else if (index === lines.length - 1) {
			content.push(text(right));
		}
		return paragraph(...content);
	});
	return { html, blocks };
}

async function openSample(page: Page, { loadedChapters, paragraphsPerChapter }: Workload) {
	const chapters = Array.from({ length: loadedChapters }, (_, index) => ({
		id: (index + 1).toString(16).padStart(32, '0'),
		title: `Chapter ${index + 1}`,
	}));
	const lines = chapters.map((_, index) => chapter(index, paragraphsPerChapter));
	const documents = new Map<string, string>();
	for (const [index, { id }] of chapters.entries()) {
		const content = lines[index].map((line) => paragraph(text(line)));
		documents.set(id, JSON.stringify({ type: 'doc', content }));
	}
	const calls = await mockDesktop(
		page,
		({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return { title: 'Generated edit benchmark', commit, chapters };
				case 'local_project_chapter':
					return documents.get(String(args?.id));
				case 'local_project_record_history':
					return { commit: recorded, parent: commit };
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ gitUndoTrial: true },
	);
	await page.goto('/');
	await chooseFile(page, 'Open Project…');
	const editor = page.getByRole('textbox', { name: 'Paged chapter', exact: true });
	const outline = page.getByRole('navigation', { name: 'Project outline' });
	await expect(editor).toBeEditable();
	for (const next of chapters.slice(1)) {
		await outline.getByRole('button', { name: next.title, exact: true }).click();
		await expect(editor.locator(`[data-chapter-start="${next.id}"]`)).toBeAttached();
	}
	const selection = lines.flat();
	const content = selection.join('');
	const end = content.length - right.length;
	const selected = content.slice(left.length, end);
	await expect.poll(() => editor.textContent()).toBe(content);
	await editor.focus();
	await selectTextRange(editor, left.length, end);
	await expect
		.poll(() =>
			editor.evaluate((root) => {
				const selection = root.ownerDocument.getSelection();
				return {
					paragraphEndpoints: [selection?.anchorNode, selection?.focusNode].every(
						(node) => node?.parentElement?.closest('p') && root.contains(node),
					),
					text: selection?.toString().replace(/\n/g, ''),
				};
			}),
		)
		.toEqual({ paragraphEndpoints: true, text: selected });
	return { editor, outline, calls, chapters, selected };
}

async function armProbe(editor: Locator, action: Action) {
	await editor.evaluate(
		(root, { action, cap }) => {
			let start: number;
			let lastFrame: number;
			let frameCount = 0;
			let longestGapMs = 0;
			let secondFrameMs: number | null = null;
			let visibleFrameMs: number | null = null;
			let firstChangedFrame: number | undefined;
			let quietFrames = 0;
			let activity = false;
			const result = Promise.withResolvers<FrameTiming>();
			Reflect.set(window, '__pagedGitEditTiming', result.promise);
			const internals = Reflect.get(window, '__TAURI_INTERNALS__') as {
				invoke: (...args: unknown[]) => Promise<unknown>;
			};
			const invoke = internals.invoke;
			const observer = new MutationObserver(() => {
				activity = true;
			});

			internals.invoke = function (command, ...args) {
				if (command === 'local_project_record_history') {
					Reflect.set(window, '__pagedGitEditRecordMs', performance.now() - start);
					internals.invoke = invoke;
				}
				return invoke.call(this, command, ...args);
			};

			function frame(): void {
				const now = performance.now();
				const elapsed = now - start;
				longestGapMs = Math.max(longestGapMs, now - lastFrame);
				lastFrame = now;
				frameCount++;
				if (frameCount === 2) {
					secondFrameMs = elapsed;
				}
				if (activity) {
					firstChangedFrame ??= frameCount;
				}
				// A frame after observing a change gives the browser a paint opportunity.
				if (firstChangedFrame !== undefined && frameCount > firstChangedFrame) {
					visibleFrameMs ??= elapsed;
				}
				quietFrames = activity ? 0 : quietFrames + 1;
				activity = false;
				if ((visibleFrameMs !== null && quietFrames >= 3) || elapsed >= cap) {
					observer.disconnect();
					result.resolve({
						secondFrameMs,
						visibleFrameMs,
						quietMs: elapsed,
						longestGapMs,
						timedOut: elapsed >= cap,
					});
				} else {
					requestAnimationFrame(frame);
				}
			}

			function endKey(): void {
				Reflect.set(window, '__pagedGitEditInputMs', performance.now() - start);
			}

			function begin(): void {
				start = performance.now();
				lastFrame = start;
				observer.observe(root, { childList: true, subtree: true, characterData: true });
				requestAnimationFrame(frame);
				if (action === 'replace') {
					// Measure the browser's keydown-to-keyup gesture, not a synthetic dispatch.
					root.ownerDocument.addEventListener('keyup', endKey, { capture: true, once: true });
				}
			}

			root.addEventListener(action === 'replace' ? 'keydown' : action, begin, {
				capture: true,
				once: true,
			});
		},
		{ action, cap: quietCapMs },
	);
}

async function edit(page: Page, editor: Locator, action: Action, html: string) {
	if (action === 'replace') {
		await page.keyboard.press('x');
		return;
	}
	return editor.evaluate(
		(root, { action, html }) => {
			const data = new DataTransfer();
			let clipboardWriteMs = 0;
			let clipboardWrites = 0;
			if (action === 'paste') {
				data.setData('text/html', html);
			} else {
				const setData = data.setData.bind(data);
				data.setData = (format, value) => {
					const before = performance.now();
					setData(format, value);
					clipboardWriteMs += performance.now() - before;
					clipboardWrites++;
				};
			}
			const event = new ClipboardEvent(action, {
				clipboardData: data,
				bubbles: true,
				cancelable: true,
			});
			const start = performance.now();
			root.dispatchEvent(event);
			const inputMs = performance.now() - start;
			Reflect.set(window, '__pagedGitEditInputMs', inputMs);
			return { text: data.getData('text/plain'), clipboardWriteMs, clipboardWrites };
		},
		{ action, html },
	);
}

function recordingCalls(calls: readonly Call[]) {
	return calls.filter(({ command }) => command === 'local_project_record_history');
}

async function sampleInNewPage(
	context: BrowserContext,
	action: Action,
	workload: Workload,
): Promise<Sample> {
	const page = await context.newPage();
	try {
		return await runSample(page, action, workload);
	} finally {
		await page.close();
	}
}

async function runSample(page: Page, action: Action, workload: Workload): Promise<Sample> {
	const { editor, outline, calls, chapters, selected } = await openSample(page, workload);
	const paste = action === 'paste' ? makePaste(workload.paragraphsPerChapter) : undefined;
	const expected = paste?.blocks ?? [
		paragraph(text(`${left}${action === 'replace' ? 'x' : ''}${right}`)),
	];
	expect(recordingCalls(calls)).toEqual([]);
	await armProbe(editor, action);
	const clipboard = await edit(page, editor, action, paste?.html ?? '');
	const timing = await page.evaluate(
		() => Reflect.get(window, '__pagedGitEditTiming') as Promise<FrameTiming>,
	);
	let clipboardWriteMs: number | null = null;
	if (action === 'cut') {
		expect(clipboard?.text.replace(/\n/g, '')).toBe(selected);
		expect(clipboard?.clipboardWrites).toBe(2);
		clipboardWriteMs = clipboard!.clipboardWriteMs;
	}
	const [survivor, ...retired] = chapters;
	const expectedText = expected.flatMap(({ content }) => content.map((node) => node.text)).join('');
	await expect.poll(() => editor.textContent()).toBe(expectedText);
	await expect(outline.getByRole('listitem')).toHaveText([survivor.title]);
	await expect.poll(() => recordingCalls(calls).length).toBeGreaterThan(0);
	const { inputMs, recordRequestMs } = await page.evaluate(() => ({
		inputMs: Reflect.get(window, '__pagedGitEditInputMs') as number,
		recordRequestMs: Reflect.get(window, '__pagedGitEditRecordMs') as number,
	}));
	expect(Number.isFinite(inputMs)).toBe(true);
	expect(Number.isFinite(recordRequestMs)).toBe(true);
	const encoded = JSON.stringify({ type: 'doc', content: expected });
	expect(recordingCalls(calls)).toEqual([
		{
			command: 'local_project_record_history',
			args: {
				baseCommit: commit,
				chapters: [survivor],
				edits: [{ id: survivor.id, document: encoded }],
				retiredChapterIds: retired.map(({ id }) => id),
			},
		},
	]);
	return {
		...timing,
		inputMs,
		clipboardWriteMs,
		recordRequestMs,
		payloadBytes: Buffer.byteLength(encoded),
	};
}

function reachedCeiling(sample: Sample): boolean {
	// Frame checkpoints other than quiet occur within its observation window.
	return Math.max(sample.inputMs, sample.quietMs, sample.recordRequestMs) >= stopMs;
}

function summarize(samples: readonly Sample[], field: keyof Omit<Sample, 'timedOut'>): string {
	const values = samples.map((sample) => sample[field]);
	const times = values.filter((value) => value !== null).toSorted((a, b) => a - b);
	if (!times.length) {
		return '—';
	}
	const lower = times[Math.floor((times.length - 1) / 2)];
	const upper = times[Math.floor(times.length / 2)];
	const median = (lower + upper) / 2;
	return `${median.toFixed(1)} / ${times.at(-1)?.toFixed(1)}`;
}

for (const action of actions) {
	for (const { name, workloads } of sweeps) {
		test(`${action}: ${name}`, async ({ context, browserName }, testInfo) => {
			const rows = [];
			for (const workload of workloads) {
				const samples: Sample[] = [];
				const { loadedChapters, paragraphsPerChapter } = workload;
				const label = `${loadedChapters} chapters × ${paragraphsPerChapter} paragraphs`;
				for (let index = 0; index < sampleCount; index++) {
					const sample = await test.step(label, () => sampleInNewPage(context, action, workload));
					samples.push(sample);
					if (reachedCeiling(sample)) {
						break;
					}
				}
				const stopped = samples.some(reachedCeiling);
				rows.push({ ...workload, samples, stopped });
				if (stopped) {
					break;
				}
			}
			console.table(
				rows.map(({ loadedChapters, paragraphsPerChapter, samples, stopped }) => ({
					browserName,
					action,
					loadedChapters,
					paragraphsPerChapter,
					samples: samples.length,
					inputMs: summarize(samples, 'inputMs'),
					clipboardWriteMs: summarize(samples, 'clipboardWriteMs'),
					secondFrameMs: summarize(samples, 'secondFrameMs'),
					visibleFrameMs: summarize(samples, 'visibleFrameMs'),
					quietMs: summarize(samples, 'quietMs'),
					longestGapMs: summarize(samples, 'longestGapMs'),
					recordRequestMs: summarize(samples, 'recordRequestMs'),
					bytes: samples[0].payloadBytes,
					capped: samples.some((sample) => sample.timedOut),
					stopped,
				})),
			);
			const inputPhase =
				action === 'replace' ? 'keydown to keyup' : 'synchronous clipboard dispatch';
			await testInfo.attach('paged-git-edit-samples', {
				body: JSON.stringify(
					{ browserName, action, inputPhase, stopMs, quietCapMs, rows },
					null,
					2,
				),
				contentType: 'application/json',
			});
		});
	}
}
