import { writeFile } from 'node:fs/promises';
import { arch, platform, release, totalmem } from 'node:os';
import { expect, test, type CDPSession, type Locator, type Page } from '@playwright/test';
import { chooseFile, mockDesktop, openFile, type Call } from '../e2e/fixtures/local-project';

const chapterCount = 64;
const paragraphsPerChapter = 24;
const passage =
	'The lantern swung above the empty road as the last carriage carried a sealed letter across the valley before sunrise.';
const chapters = Array.from({ length: chapterCount }, (_, index) => ({
	id: String(index + 1).padStart(32, '0'),
	title: `Chapter ${index + 1}`,
}));

function generateBody(title: string) {
	const paragraphs = Array.from({ length: paragraphsPerChapter }, (_, index) => ({
		type: 'paragraph',
		content: [
			{ type: 'text', text: `${title} paragraph ${index + 1}: ${passage} ` },
			{ type: 'text', text: passage, marks: [{ type: 'italic' }] },
			{ type: 'text', text: ` ${passage}` },
		],
	}));
	return {
		type: 'doc',
		content: [
			{ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: title }] },
			...paragraphs.slice(0, 12),
			{ type: 'pageEnd' },
			...paragraphs.slice(12),
		],
	};
}

function readIds(calls: Call[]): unknown[] {
	return calls
		.filter(({ command }) => command === 'local_project_chapter')
		.map(({ args }) => args?.id);
}

async function measure(page: Page, label: string, action: () => Promise<void>) {
	await page.evaluate(() => {
		let maxFrameGap = 0;
		let previous = performance.now();
		let frame = 0;
		function sample(now: number) {
			maxFrameGap = Math.max(maxFrameGap, now - previous);
			previous = now;
			frame = requestAnimationFrame(sample);
		}
		frame = requestAnimationFrame(sample);
		Reflect.set(window, 'stopManuscriptFrameProbe', () => {
			cancelAnimationFrame(frame);
			return maxFrameGap;
		});
	});
	const start = performance.now();
	await action();
	const elapsedMs = performance.now() - start;
	const maxFrameGapMs = await page.evaluate(async () => {
		await new Promise(requestAnimationFrame);
		await new Promise(requestAnimationFrame);
		return Reflect.get(window, 'stopManuscriptFrameProbe')() as number;
	});
	return { label, elapsedMs, maxFrameGapMs };
}

async function memoryAt(cdp: CDPSession, editor: Locator, label: string) {
	await cdp.send('HeapProfiler.collectGarbage');
	const heap = await cdp.send('Runtime.getHeapUsage');
	const dom = await cdp.send('Memory.getDOMCounters');
	const editorBlocks = await editor.locator(':scope > *').count();
	return {
		label,
		jsHeapUsedBytes: heap.usedSize,
		embedderHeapUsedBytes: heap.embedderHeapUsedSize,
		domNodes: dom.nodes,
		editorBlocks,
	};
}

async function measureTyping(page: Page, paragraph: Locator, label: string) {
	const typed = 'Sample text. ';
	await paragraph.evaluate((element) => {
		const editor = element.closest<HTMLElement>('[contenteditable=true]');
		const text = element.firstChild;
		if (!editor || !(text instanceof Text)) {
			throw new Error('Expected an editable paragraph with opening text.');
		}
		editor.focus();
		window.getSelection()?.collapse(text, 0);
		const timings: number[] = [];
		Reflect.set(window, 'manuscriptTypingTimings', timings);
		const signal = new AbortController();
		Reflect.set(window, 'stopManuscriptTypingProbe', () => signal.abort());
		editor.addEventListener(
			'beforeinput',
			(event) => {
				if (event.inputType === 'insertText') {
					const start = performance.now();
					requestAnimationFrame(() => {
						requestAnimationFrame(() => timings.push(performance.now() - start));
					});
				}
			},
			{ capture: true, signal: signal.signal },
		);
	});
	await page.keyboard.type(typed, { delay: 40 });
	await expect.poll(async () => (await paragraph.textContent())?.startsWith(typed)).toBe(true);
	const samples = () =>
		page.evaluate(() => Reflect.get(window, 'manuscriptTypingTimings') as number[]);
	await expect.poll(async () => (await samples()).length).toBe(typed.length);
	const beforeInputToSecondFrameMs = await samples();
	await page.evaluate(() => Reflect.get(window, 'stopManuscriptTypingProbe')());
	const sorted = [...beforeInputToSecondFrameMs].sort((a, b) => a - b);
	return {
		label,
		beforeInputToSecondFrameMs,
		medianMs: sorted[Math.floor(sorted.length / 2)],
		maxMs: sorted.at(-1),
	};
}

async function prepareChapterDrag(page: Page, outline: Locator, from: number, after: number) {
	const rows = outline.getByRole('listitem');
	await rows.nth(after - 1).evaluate((row) => row.scrollIntoView({ block: 'center' }));
	const target = rows.nth(after - 1);
	const handle = rows.nth(from - 1).locator('[draggable=true]');
	await handle.hover();
	const destination = await target.boundingBox();
	if (!destination) {
		throw new Error('The chapter drag target is not visible.');
	}
	const x = destination.x + destination.width / 2;
	const y = destination.y + destination.height * 0.75;
	expect(y).toBeGreaterThan(0);
	expect(y).toBeLessThan(page.viewportSize()!.height);
	return async () => {
		await page.mouse.down();
		await page.mouse.move(x, y, { steps: 8 });
		await page.mouse.move(x + 1, y);
		await page.mouse.up();
	};
}

test('reports default manuscript open, retained jumps, typing, memory, and a chapter drag', async ({
	page,
	browser,
}, testInfo) => {
	const bodies = new Map(
		chapters.map(({ id, title }) => [id, JSON.stringify(generateBody(title))]),
	);
	const calls = await mockDesktop(page, ({ command, args }) => {
		if (command === 'local_project_open') {
			return { title: 'Generated manuscript', commit: 'baseline', chapters };
		}
		if (command === 'local_project_chapter' && typeof args?.id === 'string') {
			const body = bodies.get(args.id);
			if (body) {
				return body;
			}
		}
		if (command === 'local_project_save') {
			return { commit: 'benchmark-save', visibleFilesCurrent: true, indexCurrent: true };
		}
		throw new Error(`Unexpected project request: ${command}`);
	});
	const errors: string[] = [];
	page.on('pageerror', (error) => errors.push(error.message));
	await page.goto('/');
	const open = await openFile(page, 'Open Project…');
	const workspace = page.getByRole('region', { name: 'Local project workspace' });
	const outline = workspace.getByRole('navigation', { name: 'Project outline' });
	const editor = workspace.getByRole('textbox', { name: 'Manuscript', exact: true });
	const title = (number: number) => `Chapter ${number}`;
	const button = (number: number) =>
		outline.getByRole('button', { name: title(number), exact: true });
	const opening = (number: number) =>
		editor.locator('p').filter({ hasText: `${title(number)} paragraph 1:` });
	const expectedReads = (count: number) => chapters.slice(0, count).map(({ id }) => id);
	const operations = [];
	const memory = [];
	const typing = [];

	operations.push(
		await measure(page, 'Open project → first chapter editable', async () => {
			await open.click();
			await expect(editor).toBeEditable();
			await expect(opening(1)).toBeVisible();
		}),
	);
	expect(readIds(calls)).toEqual(expectedReads(1));
	await page.evaluate(() => document.fonts.ready.then(() => undefined));
	const cdp = await page.context().newCDPSession(page);
	memory.push(await memoryAt(cdp, editor, '1 chapter'));
	typing.push(await measureTyping(page, opening(1), '1 chapter'));
	for (const destination of [16, 48]) {
		await button(destination).scrollIntoViewIfNeeded();
		operations.push(
			await measure(page, `Retained jump to chapter ${destination}`, async () => {
				await button(destination).click();
				await expect(button(destination)).toHaveAttribute('aria-current', 'true');
				await expect(opening(destination)).toBeVisible();
			}),
		);
		expect(readIds(calls)).toEqual(expectedReads(destination));
		await expect(editor.locator('p')).toHaveCount(destination * paragraphsPerChapter);
		memory.push(await memoryAt(cdp, editor, `${destination} chapters`));
	}
	typing.push(await measureTyping(page, opening(48), '48 chapters'));

	const drag = await prepareChapterDrag(page, outline, 48, 52);
	operations.push(
		await measure(page, 'Drag chapter 48 after unread chapter 52', async () => {
			await drag();
			await expect(
				outline
					.getByRole('listitem')
					.nth(51)
					.getByRole('button', { name: 'Chapter 48', exact: true }),
			).toBeVisible();
			await expect(editor.locator('p')).toHaveCount(52 * paragraphsPerChapter);
		}),
	);
	expect(readIds(calls)).toEqual(expectedReads(52));
	memory.push(await memoryAt(cdp, editor, '52 chapters'));

	await button(chapterCount).scrollIntoViewIfNeeded();
	operations.push(
		await measure(page, 'Retained jump to the final chapter', async () => {
			await button(chapterCount).click();
			await expect(button(chapterCount)).toHaveAttribute('aria-current', 'true');
			await expect(editor.locator('p')).toHaveCount(chapterCount * paragraphsPerChapter);
		}),
	);
	expect(readIds(calls)).toEqual(expectedReads(chapterCount));
	memory.push(await memoryAt(cdp, editor, `${chapterCount} chapters`));

	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const save = calls.find(({ command }) => command === 'local_project_save')?.args;
	const order = [
		...chapters.slice(0, 47),
		...chapters.slice(48, 52),
		chapters[47],
		...chapters.slice(52),
	];
	expect(save?.chapters).toEqual(order);
	expect(save?.retiredChapterIds).toBeUndefined();
	expect(save?.edits).toEqual(
		[chapters[0], chapters[47]].map(({ id }) => ({
			id,
			document: expect.stringContaining('Sample text. '),
		})),
	);
	expect(errors).toEqual([]);

	const report = {
		environment: {
			browser: browser.version(),
			platform: platform(),
			release: release(),
			arch: arch(),
			node: process.version,
			systemMemoryBytes: totalmem(),
			viewport: page.viewportSize(),
		},
		fixture: {
			chapterCount,
			paragraphsPerChapter,
			proseWordsPerParagraph: passage.split(' ').length * 3,
			transport: 'mock desktop bridge',
		},
		operations,
		memory,
		typing,
		readChapterIds: readIds(calls),
	};
	const reportPath = testInfo.outputPath('manuscript-benchmark.json');
	await writeFile(reportPath, JSON.stringify(report, null, 2));
	await testInfo.attach('manuscript-benchmark', {
		path: reportPath,
		contentType: 'application/json',
	});
	console.table(operations);
	console.table(memory);
	console.table(typing.map(({ label, medianMs, maxMs }) => ({ label, medianMs, maxMs })));
});
