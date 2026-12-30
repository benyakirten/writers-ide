import { setTimeout as delay } from 'node:timers/promises';
import { expect, test, type Page } from '@playwright/test';
import {
	attachReport,
	chapterCount,
	focusParagraphStart,
	generateBody,
	measure,
	memoryAt,
	paragraphsPerChapter,
} from './manuscript-benchmark-helpers';

type Strategy = 'contiguous' | 'windowed';
type Report = { loaded: number[]; current: number; selected: string; undo: number; redo: number };
const sourceEdit = 'Source draft. ';
const destinationEdit = 'Destination draft. ';
const numbers = (first: number, last: number) =>
	Array.from({ length: last - first + 1 }, (_, index) => first + index);

function fixtureBodies() {
	return numbers(1, chapterCount).map((number) => generateBody(`Chapter ${number}`));
}

async function openFixture(
	page: Page,
	strategy: Strategy,
	readDelayMs: number,
	beforeRead?: (chapter: number) => void | Promise<void>,
) {
	const bodies = fixtureBodies();
	const serialized = bodies.map((body) => JSON.stringify(body));
	const reads: number[] = [];
	const pageErrors: string[] = [];
	let active = 0;
	let maxConcurrentReads = 0;
	page.on('pageerror', (error) => pageErrors.push(error.message));
	await page.exposeFunction('readSparseManuscriptChapter', async (number: number) => {
		const document = serialized[number - 1];
		if (typeof document !== 'string') {
			throw new Error(`Unexpected chapter request: ${number}`);
		}
		reads.push(number);
		active++;
		maxConcurrentReads = Math.max(active, maxConcurrentReads);
		try {
			await beforeRead?.(number);
			if (readDelayMs) {
				await delay(readDelayMs);
			}
			return document;
		} finally {
			active--;
		}
	});
	await page.goto(`/?case=sparse-manuscript&strategy=${strategy}`);
	const editor = page.getByRole('textbox', { name: 'Sparse manuscript', exact: true });
	const outline = page.getByRole('navigation', { name: 'Chapter destinations', exact: true });
	const chapter = (number: number) =>
		outline.getByRole('button', { name: `Chapter ${number}`, exact: true });
	const opening = (number: number) =>
		editor.locator('p').filter({ hasText: `Chapter ${number} paragraph 1:` });
	const output = page.getByTestId('sparse-manuscript-report');
	const report = async (): Promise<Report> => JSON.parse((await output.textContent()) ?? 'null');
	await expect(editor).toBeEditable();
	await expect(chapter(1)).toHaveAttribute('aria-current', 'true');
	await expect(chapter(1)).toBeEnabled();
	await page.evaluate(() => document.fonts.ready.then(() => undefined));
	return {
		bodies,
		reads,
		pageErrors,
		editor,
		chapter,
		opening,
		report,
		maxConcurrentReads: () => maxConcurrentReads,
		readBodyBytes: (chapters: number[]) =>
			chapters.reduce((sum, chapter) => sum + Buffer.byteLength(serialized[chapter - 1]), 0),
	};
}

function expectedSelection(bodies: ReturnType<typeof fixtureBodies>) {
	const blocks: string[] = [];
	for (const chapter of numbers(1, 32)) {
		const body = bodies[chapter - 1];
		for (const [index, block] of body.content.entries()) {
			if (!('content' in block) || !block.content) {
				continue;
			}
			const prefix =
				index === 1 && chapter === 1
					? sourceEdit
					: index === 1 && chapter === 32
						? destinationEdit
						: '';
			blocks.push(prefix + block.content.map(({ text }) => text).join(''));
		}
	}
	return blocks.join('\n');
}

const strategies: readonly Strategy[] = ['contiguous', 'windowed'];
for (const readDelayMs of [0, 5]) {
	for (const strategy of strategies) {
		test(`${strategy} manuscript, ${readDelayMs} ms mock delay`, async ({
			page,
			browser,
		}, testInfo) => {
			const fixture = await openFixture(page, strategy, readDelayMs);
			const { bodies, reads, pageErrors, editor, chapter, opening, report, readBodyBytes } =
				fixture;
			expect(reads).toEqual([1]);
			const source = opening(1);
			const destination = opening(32);
			await focusParagraphStart(source);
			await page.keyboard.insertText(sourceEdit);
			await expect(source).toContainText(sourceEdit.trimEnd());
			await expect.poll(async () => (await report()).undo).toBe(1);
			const cdp = await page.context().newCDPSession(page);
			const initial = await memoryAt(cdp, editor, 'before jump');

			const windowed = strategy === 'windowed';
			const jumpReads = windowed ? [2, 31, 32, 33] : numbers(2, 32);
			const firstSpan = [1, ...jumpReads];
			await chapter(32).scrollIntoViewIfNeeded();
			const jump = await measure(page, 'Chapter 1 → 32', async () => {
				await chapter(32).click();
				await expect(chapter(32)).toHaveAttribute('aria-current', 'true');
				await expect(chapter(32)).toBeEnabled();
			});
			expect(reads).toEqual(firstSpan);
			expect((await report()).loaded).toEqual(firstSpan);
			await expect(editor.locator('p')).toHaveCount(firstSpan.length * paragraphsPerChapter);
			await expect(editor.locator('.sparse-gap')).toHaveCount(windowed ? 1 : 0);
			const afterJump = await memoryAt(cdp, editor, 'after jump');

			await focusParagraphStart(destination);
			await page.keyboard.insertText(destinationEdit);
			await expect(destination).toContainText(destinationEdit.trimEnd());
			await expect.poll(async () => (await report()).undo).toBe(2);
			const revisitReads = windowed ? [15, 16, 17] : [];
			await chapter(16).scrollIntoViewIfNeeded();
			const revisit = await measure(page, 'Visit Chapter 16', async () => {
				await chapter(16).click();
				await expect(chapter(16)).toHaveAttribute('aria-current', 'true');
				await expect(chapter(16)).toBeEnabled();
			});
			expect(reads).toEqual([...firstSpan, ...revisitReads]);
			await editor.press('ControlOrMeta+z');
			await expect(destination).not.toContainText(destinationEdit.trimEnd());
			await expect(source).toContainText(sourceEdit.trimEnd());
			await editor.press('ControlOrMeta+z');
			await expect(source).not.toContainText(sourceEdit.trimEnd());
			await editor.press('ControlOrMeta+Shift+z');
			await expect(source).toContainText(sourceEdit.trimEnd());
			await editor.press('ControlOrMeta+Shift+z');
			await expect(destination).toContainText(destinationEdit.trimEnd());

			await chapter(1).click();
			await expect(chapter(1)).toHaveAttribute('aria-current', 'true');
			await chapter(32).scrollIntoViewIfNeeded();
			const selection = await measure(page, 'Select from Chapter 1 through 32', async () => {
				await chapter(32).click({ modifiers: ['Shift'] });
				await expect(chapter(32)).toHaveAttribute('aria-current', 'true');
				await expect(chapter(32)).toBeEnabled();
			});
			const selectionReads = windowed ? [...numbers(3, 14), ...numbers(18, 30)] : [];
			expect(reads).toEqual([...firstSpan, ...revisitReads, ...selectionReads]);
			const selected = await report();
			expect(selected.loaded).toEqual(numbers(1, windowed ? 33 : 32));
			expect(selected.selected).toBe(expectedSelection(bodies));
			await expect(editor.locator('.sparse-gap')).toHaveCount(0);
			const afterSelection = await memoryAt(cdp, editor, 'after selection');
			await editor.press('ControlOrMeta+z');
			await expect(destination).not.toContainText(destinationEdit.trimEnd());
			await editor.press('ControlOrMeta+Shift+z');
			await expect(destination).toContainText(destinationEdit.trimEnd());
			expect(pageErrors).toEqual([]);
			expect(fixture.maxConcurrentReads()).toBe(1);

			const phases = [
				{ ...jump, reads: jumpReads, bodyBytes: readBodyBytes(jumpReads) },
				{ ...revisit, reads: revisitReads, bodyBytes: readBodyBytes(revisitReads) },
				{ ...selection, reads: selectionReads, bodyBytes: readBodyBytes(selectionReads) },
			];
			await attachReport(testInfo, {
				strategy,
				readDelayMs,
				browser: browser.version(),
				viewport: page.viewportSize(),
				chapterCount,
				paragraphsPerChapter,
				phases,
				mountedAfterJump: firstSpan,
				memory: [initial, afterJump, afterSelection],
				totalBodyReads: reads.length,
			});
			console.table(phases.map(({ reads, ...phase }) => ({ ...phase, reads: reads.length })));
			console.table([initial, afterJump, afterSelection]);
		});
	}
}

test('a failed windowed batch does not mount its partial chapters', async ({ page }) => {
	const held = Promise.withResolvers<void>();
	let fail = true;
	const { reads, editor, chapter, opening, report } = await openFixture(
		page,
		'windowed',
		0,
		async (number) => {
			if (number === 31 && fail) {
				await held.promise;
				throw new Error('The window read failed.');
			}
		},
	);
	await focusParagraphStart(opening(1));
	await page.keyboard.insertText(sourceEdit);
	await expect(opening(1)).toContainText(sourceEdit.trimEnd());
	const before = await report();
	await chapter(32).click();
	await expect.poll(() => reads).toEqual([1, 2, 31]);
	expect(await report()).toEqual(before);
	await expect(editor.locator('p')).toHaveCount(paragraphsPerChapter);
	held.resolve();
	await expect(page.getByRole('alert')).toContainText('The window read failed.');
	expect(await report()).toEqual(before);
	fail = false;
	await chapter(32).click();
	await expect(chapter(32)).toHaveAttribute('aria-current', 'true');
	expect(reads).toEqual([1, 2, 31, 2, 31, 32, 33]);
	await expect(opening(1)).toContainText(sourceEdit.trimEnd());
});
