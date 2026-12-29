import { expect, test, type BrowserContext, type Locator, type Page } from '@playwright/test';
import { chooseFile, mockDesktop, type Call } from '../e2e/fixtures/local-project';
import { selectTextRange } from '../e2e/fixtures/pagination-selection';

type Action = 'cut' | 'replace' | 'paste';
type Timing = {
	dispatchMs?: number;
	secondFrameMs: number;
	quietMs: number;
	longestGapMs: number;
	timedOut: boolean;
};
type Sample = Timing & { recordRequestMs: number; payloadBytes: number };
const actions: readonly Action[] = ['cut', 'replace', 'paste'];
const left = 'Keep left. ';
const right = ' Keep right.';
const discard = 'Discard this.';
const commit = 'a'.repeat(40);
const recorded = 'b'.repeat(40);
const stopMs = 900;
const quietCapMs = 1_000;
const sizes = process.env.WIDE_BULK_BENCHMARK_QUICK === '1' ? [24] : [24, 96, 384, 768, 1_536];
const sampleCount = process.env.WIDE_BULK_BENCHMARK_QUICK === '1' ? 1 : 3;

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

async function openSample(page: Page, count: number, span: number) {
	const chapters = Array.from({ length: span }, (_, index) => ({
		id: (index + 1).toString(16).padStart(32, '0'),
		title: `Chapter ${index + 1}`,
	}));
	const lines = chapters.map((_, index) => chapter(index, count));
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
	await editor.focus();
	await selectTextRange(editor, left.length, end);
	await expect
		.poll(() => editor.evaluate(() => getSelection()?.toString().replace(/\n/g, '')))
		.toBe(selected);
	return { editor, outline, calls, chapters, selected, lines };
}

async function armProbe(editor: Locator, action: Action) {
	await editor.evaluate(
		(root, { action, cap }) => {
			let start: number;
			let lastFrame: number;
			let frameCount = 0;
			let longestGapMs = 0;
			let secondFrameMs = 0;
			let quietFrames = 0;
			let changed = false;
			let activity = false;
			const result = Promise.withResolvers<Timing>();
			Reflect.set(window, '__pagedGitEditTiming', result.promise);
			const internals = Reflect.get(window, '__TAURI_INTERNALS__') as {
				invoke: (...args: unknown[]) => Promise<unknown>;
			};
			const invoke = internals.invoke;
			const observer = new MutationObserver(() => {
				activity = true;
				changed = true;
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
				quietFrames = activity ? 0 : quietFrames + 1;
				activity = false;
				if (frameCount >= 2 && ((changed && quietFrames >= 3) || elapsed >= cap)) {
					observer.disconnect();
					result.resolve({
						secondFrameMs,
						quietMs: elapsed,
						longestGapMs,
						timedOut: elapsed >= cap,
					});
				} else {
					requestAnimationFrame(frame);
				}
			}

			function begin(): void {
				start = performance.now();
				lastFrame = start;
				observer.observe(root, { childList: true, subtree: true, characterData: true });
				requestAnimationFrame(frame);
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
			if (action === 'paste') {
				data.setData('text/html', html);
			}
			const event = new ClipboardEvent(action, {
				clipboardData: data,
				bubbles: true,
				cancelable: true,
			});
			const start = performance.now();
			root.dispatchEvent(event);
			const dispatchMs = performance.now() - start;
			return { dispatchMs, clipboard: data.getData('text/plain') };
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
	count: number,
): Promise<Sample> {
	const page = await context.newPage();
	try {
		return await runSample(page, action, count);
	} finally {
		await page.close();
	}
}

async function runSample(page: Page, action: Action, count: number): Promise<Sample> {
	const { editor, outline, calls, chapters, selected } = await openSample(page, count, 2);
	const paste = action === 'paste' ? makePaste(count) : undefined;
	const expected = paste?.blocks ?? [
		paragraph(text(`${left}${action === 'replace' ? 'x' : ''}${right}`)),
	];
	await armProbe(editor, action);
	const result = await edit(page, editor, action, paste?.html ?? '');
	if (action === 'cut') {
		expect(result?.clipboard.replace(/\n/g, '')).toBe(selected);
	}
	await expect.poll(() => recordingCalls(calls).length).toBe(1);
	const [record] = recordingCalls(calls);
	const [survivor, retired] = chapters;
	const encoded = JSON.stringify({ type: 'doc', content: expected });
	expect(record.args).toEqual({
		baseCommit: commit,
		chapters: [survivor],
		edits: [{ id: survivor.id, document: encoded }],
		retiredChapterIds: [retired.id],
	});
	await expect(outline.getByRole('listitem')).toHaveText([survivor.title]);
	const timing = await page.evaluate(
		() => Reflect.get(window, '__pagedGitEditTiming') as Promise<Timing>,
	);
	const recordRequestMs = await page.evaluate(
		() => Reflect.get(window, '__pagedGitEditRecordMs') as number,
	);
	expect(Number.isFinite(recordRequestMs)).toBe(true);
	return {
		...timing,
		dispatchMs: result?.dispatchMs,
		recordRequestMs,
		payloadBytes: Buffer.byteLength(encoded),
	};
}

function summarize(samples: readonly Sample[], field: keyof Omit<Sample, 'timedOut'>): string {
	const values = samples.map((sample) => sample[field]);
	const times = values.filter((value) => value !== undefined).toSorted((a, b) => a - b);
	if (!times.length) {
		return '—';
	}
	return `${times[Math.floor(times.length / 2)].toFixed(1)} / ${times.at(-1)?.toFixed(1)}`;
}

for (const action of actions) {
	test(`${action}: measure verified edits across one paged chapter boundary`, async ({
		context,
		browserName,
	}, testInfo) => {
		const rows = [];
		await sampleInNewPage(context, action, sizes[0]);
		for (const paragraphsPerChapter of sizes) {
			const samples: Sample[] = [];
			for (let index = 0; index < sampleCount; index++) {
				const sample = await sampleInNewPage(context, action, paragraphsPerChapter);
				samples.push(sample);
				if (Math.max(sample.quietMs, sample.recordRequestMs) >= stopMs) {
					break;
				}
			}
			rows.push({ paragraphsPerChapter, samples });
			if (samples.some((sample) => Math.max(sample.quietMs, sample.recordRequestMs) >= stopMs)) {
				break;
			}
		}
		console.table(
			rows.map(({ paragraphsPerChapter, samples }) => ({
				browserName,
				action,
				paragraphsPerChapter,
				samples: samples.length,
				dispatch: summarize(samples, 'dispatchMs'),
				secondFrame: summarize(samples, 'secondFrameMs'),
				quiet: summarize(samples, 'quietMs'),
				longestGap: summarize(samples, 'longestGapMs'),
				recordRequest: summarize(samples, 'recordRequestMs'),
				bytes: samples[0].payloadBytes,
				capped: samples.some((sample) => sample.timedOut),
			})),
		);
		await testInfo.attach('paged-git-edit-samples', {
			body: JSON.stringify(rows, null, 2),
			contentType: 'application/json',
		});
	});

	test(`${action}: confirm a three-chapter selection is not committed`, async ({ page }) => {
		const { editor, outline, calls, chapters, lines } = await openSample(page, 6, 3);
		await edit(page, editor, action, '<p>New text</p>');
		await expect(page.getByRole('alert')).toContainText('could not be verified');
		await expect(outline.getByRole('listitem')).toHaveText(chapters.map(({ title }) => title));
		expect(await editor.textContent()).toBe(lines.flat().join(''));
		expect(recordingCalls(calls)).toEqual([]);
	});
}
