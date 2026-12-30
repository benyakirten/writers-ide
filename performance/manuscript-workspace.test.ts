import { arch, platform, release, totalmem } from 'node:os';
import { setTimeout as delay } from 'node:timers/promises';
import { expect, test, type Browser, type Locator, type Page } from '@playwright/test';
import { chooseFile, mockDesktop, openFile, type Call } from '../e2e/fixtures/local-project';

import {
	chapterCount,
	paragraphsPerChapter,
	passage,
	chapters,
	generateBody,
	measure,
	memoryAt,
	focusParagraphStart,
	attachReport,
} from './manuscript-benchmark-helpers';

function readIds(calls: Call[]): unknown[] {
	return calls
		.filter(({ command }) => command === 'local_project_chapter')
		.map(({ args }) => args?.id);
}

async function measureTyping(page: Page, paragraph: Locator, label: string) {
	const typed = 'Sample text. ';
	await focusParagraphStart(paragraph);
	await paragraph.evaluate((element) => {
		const editor = element.closest<HTMLElement>('[contenteditable=true]');
		if (!editor) {
			throw new Error('Expected the manuscript editor.');
		}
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
	const handle = rows.nth(from - 1).locator('[draggable=true]');
	await handle.hover();
	const origin = await handle.boundingBox();
	if (!origin) {
		throw new Error('The chapter drag handle is not visible.');
	}
	return async () => {
		await page.mouse.down();
		try {
			await page.mouse.move(origin.x + origin.width / 2 + 8, origin.y + origin.height / 2 - 6);
			const target = outline.locator(`[data-drop-slot="${after}"]`);
			await target.scrollIntoViewIfNeeded();
			const destination = await target.boundingBox();
			if (!destination) {
				throw new Error('The chapter drag target is not visible.');
			}
			const x = destination.x + destination.width / 2;
			const y = destination.y + destination.height / 2;
			await page.mouse.move(x, y);
			await page.mouse.move(x + 1, y);
		} finally {
			await page.mouse.up();
		}
	};
}

async function prepareManuscript(page: Page, readDelayMs = 0) {
	const bodies = new Map(
		chapters.map(({ id, title }) => [id, JSON.stringify(generateBody(title))]),
	);
	const calls = await mockDesktop(page, async ({ command, args }) => {
		if (command === 'local_project_open') {
			return { title: 'Generated manuscript', commit: 'baseline', chapters };
		}
		if (command === 'local_project_chapter' && typeof args?.id === 'string') {
			const body = bodies.get(args.id);
			if (body) {
				if (readDelayMs > 0) {
					await delay(readDelayMs);
				}
				return body;
			}
		}
		if (command === 'local_project_close') {
			return;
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
	return { bodies, calls, errors, open, workspace, outline, editor, button, opening };
}

function expectedReads(count: number) {
	return chapters.slice(0, count).map(({ id }) => id);
}

function reportContext(page: Page, browser: Browser, readDelayMs = 0) {
	return {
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
			readDelayMs,
		},
	};
}

test('reports default manuscript open, retained jumps, typing, memory, and a chapter drag', async ({
	page,
	browser,
}, testInfo) => {
	const { calls, errors, open, workspace, outline, editor, button, opening } =
		await prepareManuscript(page);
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

	await attachReport(testInfo, {
		...reportContext(page, browser),
		operations,
		memory,
		typing,
		readChapterIds: readIds(calls),
	});
	console.table(operations);
	console.table(memory);
	console.table(typing.map(({ label, medianMs, maxMs }) => ({ label, medianMs, maxMs })));
});

const jumpDestination = 32;
const draftStates = ['clean', 'edited', 'redo-only'] as const;
type DraftState = (typeof draftStates)[number];
const jumpEdit = 'Unpublished opening. ';

async function setDraftState(page: Page, paragraph: Locator, draft: DraftState) {
	if (draft !== 'clean') {
		await focusParagraphStart(paragraph);
		await page.keyboard.insertText(jumpEdit);
		await expect(paragraph).toContainText(jumpEdit.trimEnd());
	}
	if (draft === 'redo-only') {
		await page.keyboard.press('ControlOrMeta+z');
		await expect(paragraph).not.toContainText(jumpEdit.trimEnd());
	}
}

async function verifyHistoryAfterJump(
	page: Page,
	editor: Locator,
	paragraph: Locator,
	draft: DraftState,
) {
	if (draft === 'redo-only') {
		await expect(paragraph).not.toContainText(jumpEdit.trimEnd());
		await editor.press('ControlOrMeta+Shift+z');
	}
	if (draft !== 'clean') {
		await expect(paragraph).toContainText(jumpEdit.trimEnd());
		await editor.press('ControlOrMeta+z');
	}
	await expect(paragraph).not.toContainText(jumpEdit.trimEnd());
}

for (const readDelayMs of [0, 5]) {
	for (const draft of draftStates) {
		test(`jump comparison: ${draft}, ${readDelayMs} ms mock delay`, async ({
			page,
			browser,
		}, testInfo) => {
			const fixture = await prepareManuscript(page, readDelayMs);
			const { bodies, calls, errors, open, workspace, editor, button, opening } = fixture;
			await open.click();
			await expect(editor).toBeEditable();
			const first = opening(1);
			await expect(first).toBeVisible();
			expect(readIds(calls)).toEqual(expectedReads(1));
			await setDraftState(page, first, draft);
			const cleanStatus = workspace.getByText('There are no unsaved edits.');
			if (draft === 'edited') {
				await expect(workspace.getByText('There are unsaved edits.')).toBeVisible();
			} else {
				await expect(cleanStatus).toBeVisible();
			}

			await page.evaluate(() => document.fonts.ready.then(() => undefined));
			const cdp = await page.context().newCDPSession(page);
			const beforeJump = await memoryAt(cdp, editor, 'before jump');
			const target = button(jumpDestination);
			await target.scrollIntoViewIfNeeded();
			const jump = await measure(page, `Chapter 1 → ${jumpDestination}`, async () => {
				await target.click();
				await expect(target).toHaveAttribute('aria-current', 'true');
				await expect(opening(jumpDestination)).toBeVisible();
			});
			const chapterIds =
				draft === 'clean'
					? [chapters[0].id, chapters[jumpDestination - 1].id]
					: expectedReads(jumpDestination);
			expect(readIds(calls)).toEqual(chapterIds);
			const mountedChapters = draft === 'clean' ? 1 : jumpDestination;
			await expect(editor.locator('p')).toHaveCount(mountedChapters * paragraphsPerChapter);
			const afterJump = await memoryAt(cdp, editor, 'after jump');
			const newBodyIds = chapterIds.slice(1);
			const bodyBytes = newBodyIds.reduce((sum, id) => sum + Buffer.byteLength(bodies.get(id)!), 0);

			await button(1).click();
			await expect(button(1)).toHaveAttribute('aria-current', 'true');
			await verifyHistoryAfterJump(page, editor, first, draft);
			expect(readIds(calls)).toEqual(chapterIds);
			await expect(cleanStatus).toBeVisible();
			await chooseFile(page, 'Close Project');
			await expect(editor).toHaveCount(0);
			expect(calls.map(({ command }) => command)).toContain('local_project_close');
			const afterClose = await memoryAt(cdp, editor, 'after close');
			// This is a second observation, not a deadline for memory reclamation.
			await delay(250);
			const afterCloseIdle = await memoryAt(cdp, editor, '250 ms after close sample');
			const memory = [beforeJump, afterJump, afterClose, afterCloseIdle];
			expect(errors).toEqual([]);

			await attachReport(testInfo, {
				...reportContext(page, browser, readDelayMs),
				draft,
				jump,
				mountedChapters,
				jumpReadChapterIds: newBodyIds,
				jumpReadBodyBytes: bodyBytes,
				memory,
			});
			console.table([
				{ draft, readDelayMs, reads: newBodyIds.length, bodyBytes, mountedChapters, ...jump },
			]);
			console.table(memory);
		});
	}
}
