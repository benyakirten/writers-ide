import { expect, test, type Locator, type Page } from '@playwright/test';

type Capture = { outline: string[]; edits: { id: string; document: unknown }[]; retired: string[] };
type Report = {
	window: number[];
	anchor: number;
	head: number;
	selected: string;
	undo: number;
	capture: Capture;
};

function chapterText(number: number, repetitions = 12): string {
	return `Text of chapter ${number}. `.repeat(repetitions).trimEnd();
}

async function report(page: Page): Promise<Report> {
	const output = page.getByTestId('report');
	await expect(output).not.toBeEmpty();
	return JSON.parse(await output.innerText());
}

async function open(page: Page, paginated = false) {
	const name = paginated ? 'paginated-incremental-manuscript' : 'incremental-manuscript';
	await page.goto(`/?case=${name}`);
	const editor = page.getByRole('textbox', { name: 'Incremental manuscript' });
	await expect(editor).toBeEditable();
	await expect(page.getByTestId('reads')).toHaveText('[2]');
	await expect(editor.locator('p')).toHaveText([chapterText(2, paginated ? 22 : 12)]);
	return editor;
}

function destination(page: Page, number: number) {
	return page.getByRole('button', { name: `Chapter ${number}`, exact: true });
}

function expectReads(page: Page, reads: number[]) {
	return expect(page.getByTestId('reads')).toHaveText(JSON.stringify(reads));
}

const selectedChapters = Array.from({ length: 14 }, (_, index) => chapterText(index + 2));
const selectedSpan = selectedChapters.join('\n');
const outline = Array.from({ length: 18 }, (_, index) => String(index + 1));

type LayoutReport = { epoch: number; measured: number[]; largestBatch: number; discarded: number };

async function layoutReport(page: Page): Promise<LayoutReport> {
	const output = page.getByTestId('layout-report');
	await expect(output).not.toBeEmpty();
	return JSON.parse(await output.innerText());
}

async function topInViewport(paragraph: Locator): Promise<number> {
	return paragraph.evaluate((element) => {
		const viewport = element.closest('.viewport')!;
		return element.getBoundingClientRect().top - viewport.getBoundingClientRect().top;
	});
}

function paginatedSelection(): string {
	return Array.from({ length: 14 }, (_, index) => chapterText(index + 2, 22)).join('\n');
}

test('wide selection lays out nearby paragraphs without measuring the entire range', async ({
	page,
}) => {
	const editor = await open(page, true);
	await expect(editor.locator('[data-stacked-page-gap]')).toHaveCount(1);
	await page.getByRole('button', { name: 'Hold next layout' }).click();
	await destination(page, 15).click({ modifiers: ['Shift'] });
	const release = page.getByRole('button', { name: 'Release layout' });
	await expect(release).toBeVisible();
	const selected = await report(page);
	expect(selected.selected).toBe(paginatedSelection());
	await expect(editor.locator('p')).toHaveCount(14);
	const paragraph = editor.locator('p').nth(5);
	await paragraph.evaluate((element) => {
		const viewport = element.closest<HTMLElement>('.viewport')!;
		viewport.scrollTop +=
			element.getBoundingClientRect().top - viewport.getBoundingClientRect().top;
	});
	const before = await topInViewport(paragraph);
	await release.click();
	await expect(paragraph.locator('[data-stacked-page-gap]')).toHaveCount(1);
	expect(Math.abs((await topInViewport(paragraph)) - before)).toBeLessThan(2);
	const layout = await layoutReport(page);
	expect(layout.largestBatch).toBeLessThanOrEqual(2);
	expect(layout.measured.length).toBeLessThan(14);
	await expect.poll(() => report(page)).toEqual(selected);
});

test('resizing discards a held page measurement and keeps the range editable', async ({ page }) => {
	const editor = await open(page, true);
	await expect(editor.locator('[data-stacked-page-gap]')).toHaveCount(1);
	await page.getByRole('button', { name: 'Hold next layout' }).click();
	await destination(page, 15).click({ modifiers: ['Shift'] });
	const release = page.getByRole('button', { name: 'Release layout' });
	await expect(release).toBeVisible();
	const selected = await report(page);
	expect(selected.selected).toBe(paginatedSelection());
	const before = await layoutReport(page);
	await page.getByRole('button', { name: 'Use wide pages' }).click();
	await expect.poll(async () => (await layoutReport(page)).epoch).toBeGreaterThan(before.epoch);
	await release.click();
	await expect.poll(async () => (await layoutReport(page)).discarded).toBe(before.discarded + 1);
	await expect.poll(() => report(page)).toEqual(selected);
	await page.keyboard.insertText('Replaced. ');
	await expect(editor.locator('p')).toHaveText(['Replaced.']);
	expect((await report(page)).capture.retired).toEqual(outline.slice(2, 15));
	await page.keyboard.press('ControlOrMeta+z');
	await expect.poll(() => report(page)).toEqual(selected);
});

test('typing can continue while a measured page gap is held', async ({ page }) => {
	const editor = await open(page, true);
	await expect(editor.locator('[data-stacked-page-gap]')).toHaveCount(1);
	await page.getByRole('button', { name: 'Hold next layout' }).click();
	await destination(page, 8).click();
	const release = page.getByRole('button', { name: 'Release layout' });
	await expect(release).toBeVisible();
	const before = await layoutReport(page);
	await editor.focus();
	await page.keyboard.insertText('New text. ');
	await expect(editor.locator('p')).toHaveText(`New text. ${chapterText(8, 22)}`);
	await expect.poll(async () => (await layoutReport(page)).epoch).toBeGreaterThan(before.epoch);
	await release.click();
	await expect.poll(async () => (await layoutReport(page)).discarded).toBe(before.discarded + 1);
	await page.keyboard.press('ControlOrMeta+z');
	await expect(editor.locator('p')).toHaveText(chapterText(8, 22));
});

test('a forward outline Shift-click loads one range and can replace it as one edit', async ({
	page,
}) => {
	const editor = await open(page);
	await editor.focus();
	await page.keyboard.press('ArrowRight');
	await page.keyboard.press('ArrowRight');
	await expect.poll(async () => (await report(page)).anchor).toBe(4);
	await destination(page, 15).click({ modifiers: ['Shift'] });
	await expect.poll(async () => (await report(page)).window).toEqual([2, 15]);
	await expectReads(
		page,
		Array.from({ length: 14 }, (_, index) => index + 2),
	);
	const range = await report(page);
	expect(range.selected).toBe(selectedSpan.slice(2));
	expect(range.anchor).toBe(4);
	expect(range.anchor).toBeLessThan(range.head);
	expect(range.undo).toBe(0);
	expect(range.capture).toEqual({ outline, edits: [], retired: [] });
	await page.keyboard.insertText('Replacement. ');
	await expect(editor.locator('p')).toHaveText(['TeReplacement.']);
	await page.getByRole('button', { name: 'Capture Save' }).click();
	const capture: Capture = JSON.parse(await page.getByTestId('capture').innerText());
	expect(capture.outline).toEqual(['1', '2', '16', '17', '18']);
	expect(capture.retired).toEqual(outline.slice(2, 15));
	expect(capture.edits.map(({ id }) => id)).toEqual(['2']);
	await editor.focus();
	await page.keyboard.press('ControlOrMeta+z');
	await expect.poll(() => report(page)).toEqual(range);
});

test('a distant jump reads only its destination and backward selection fills the gap', async ({
	page,
}) => {
	const editor = await open(page);
	await destination(page, 15).click();
	await expect(editor.locator('p')).toHaveText([chapterText(15)]);
	await expectReads(page, [2, 15]);
	await destination(page, 2).click({ modifiers: ['Shift'] });
	await expect.poll(async () => (await report(page)).window).toEqual([2, 15]);
	await expectReads(page, [2, 15, ...Array.from({ length: 12 }, (_, index) => index + 3)]);
	const range = await report(page);
	expect(range.selected).toBe(`\n${selectedChapters.slice(1, -1).join('\n')}\n`);
	expect(range.head).toBe(chapterText(2).length + 2);
	expect(range.anchor).toBeGreaterThan(range.head);
	expect(range.capture).toEqual({ outline, edits: [], retired: [] });
});

test('a pending range does not cut, delete, type, or replay an edit after loading', async ({
	page,
}) => {
	const editor = await open(page);
	await editor.focus();
	await page.keyboard.press('Shift+ArrowRight');
	await expect.poll(async () => (await report(page)).selected).toBe('T');
	const before = await report(page);
	await page.getByLabel('Hold next read').check();
	await destination(page, 15).click({ modifiers: ['Shift'] });
	await expect(page.getByText('Loading selection…', { exact: true })).toBeVisible();
	await expect(page.getByText('0 of 13 chapters loaded', { exact: true })).toBeVisible();
	await expectReads(page, [2, 3]);
	await editor.focus();
	await page.keyboard.press('ControlOrMeta+x');
	await page.keyboard.press('Delete');
	await page.keyboard.press('Enter');
	await page.keyboard.insertText('Do not insert');
	await expect.poll(() => report(page)).toEqual(before);
	await page.getByRole('button', { name: 'Release read' }).click();
	await expect.poll(async () => (await report(page)).selected).toBe(selectedSpan);
	expect((await report(page)).capture).toEqual(before.capture);
	await expect(editor.locator('p').first()).toHaveText(chapterText(2));
});

test('a newer jump supersedes a held range without installing any partial selection', async ({
	page,
}) => {
	const editor = await open(page);
	const holdNext = page.getByLabel('Hold next read');
	const release = page.getByRole('button', { name: 'Release read', exact: true });
	const cancel = page.getByRole('button', { name: 'Cancel loading', exact: true });
	const selection = page.getByText('Loading selection…', { exact: true });
	const jump = page.getByText('Loading chapter…', { exact: true });
	const progress = page.getByRole('progressbar', { name: 'Chapter bodies loaded', exact: true });
	await holdNext.check();
	await page.clock.install({ time: new Date('2030-01-01T00:00:00Z') });
	await page.clock.pauseAt(new Date('2030-01-01T00:01:00Z'));

	// Dispatch clicks directly while paused so Playwright does not wait for animation frames.
	await destination(page, 15).dispatchEvent('click', { shiftKey: true });
	await expectReads(page, [2, 3]);
	await expect(cancel).toBeVisible();
	await expect(cancel).toBeEnabled();
	await expect(selection).toBeHidden();
	await page.clock.fastForward(100);

	await destination(page, 17).dispatchEvent('click');
	await expect(editor.locator('p')).toHaveText([chapterText(2)]);
	await expectReads(page, [2, 3]);
	await holdNext.press('Space');
	await expect(holdNext).toBeChecked();
	await release.dispatchEvent('click');
	await expectReads(page, [2, 3, 17]);

	// The old selection is past its threshold, but the new jump is only 199 ms old.
	await page.clock.fastForward(199);
	await expect(selection).toBeHidden();
	await expect(jump).toBeHidden();
	await expect(progress).toBeHidden();
	await expect(cancel).toBeEnabled();
	await page.clock.fastForward(1);
	await expect(jump).toBeVisible();
	await expect(selection).toBeHidden();
	await expect(progress).toBeVisible();
	await expect(page.getByText('0 of 1 chapters loaded', { exact: true })).toBeVisible();

	await page.clock.resume();
	await release.click();
	await expect(editor.locator('p')).toHaveText([chapterText(17)]);
	await expect(jump).toBeHidden();
	await expect(progress).toBeHidden();
	const current = await report(page);
	expect(current.selected).toBe('');
	expect(current.capture).toEqual({ outline, edits: [], retired: [] });
});

test('a completed chapter read never shows delayed progress', async ({ page }) => {
	const editor = await open(page);
	await page.clock.install({ time: new Date('2030-01-01T00:00:00Z') });
	await page.clock.pauseAt(new Date('2030-01-01T00:01:00Z'));

	await destination(page, 17).dispatchEvent('click');
	await expectReads(page, [2, 17]);
	await expect(editor.locator('p')).toHaveText([chapterText(17)]);
	await page.clock.fastForward(500);
	await expect(page.getByRole('progressbar', { name: 'Chapter bodies loaded' })).toHaveCount(0);
	await expect(page.getByText('Loading chapter…', { exact: true })).toHaveCount(0);
	await expect(page.getByRole('button', { name: 'Cancel loading', exact: true })).toHaveCount(0);
});

test('selecting a distant chapter keeps the live draft and its Undo history', async ({ page }) => {
	const editor = await open(page);
	await editor.focus();
	await page.keyboard.insertText('Draft. ');
	await expect(editor.locator('p')).toHaveText([`Draft. ${chapterText(2)}`]);
	await destination(page, 15).click({ modifiers: ['Shift'] });
	await expect.poll(async () => (await report(page)).selected).toBe(selectedSpan);
	const after = await report(page);
	expect(after.undo).toBe(1);
	expect(after.capture.edits.map(({ id }) => id)).toEqual(['2']);
	await page.keyboard.press('ControlOrMeta+z');
	await expect(editor.locator('p').first()).toHaveText(chapterText(2));
	await expect.poll(async () => (await report(page)).capture.edits).toEqual([]);
	expect((await report(page)).window).toEqual([2, 15]);
});

test('a distant plain jump retains a draft and its Undo history', async ({ page }) => {
	const editor = await open(page);
	await editor.focus();
	await page.keyboard.insertText('Draft. ');
	await expect.poll(async () => (await report(page)).undo).toBe(1);
	const before = await report(page);
	await page.getByLabel('Hold next read').check();
	await destination(page, 15).click();
	await expect(page.getByText('Loading chapters for jump…', { exact: true })).toBeVisible();
	await expectReads(page, [2, 3]);
	await expect.poll(() => report(page)).toEqual(before);
	await page.getByRole('button', { name: 'Release read' }).click();
	await expect.poll(async () => (await report(page)).window).toEqual([2, 15]);
	await expectReads(
		page,
		Array.from({ length: 14 }, (_, index) => index + 2),
	);
	const after = await report(page);
	expect(after.capture).toEqual(before.capture);
	expect(after.undo).toBe(1);
	expect(after.selected).toBe('');
	await expect
		.poll(() =>
			editor.evaluate((element) => {
				const selection = window.getSelection();
				return (
					selection?.focusNode?.parentElement === element.lastElementChild &&
					selection.focusOffset === 0
				);
			}),
		)
		.toBe(true);
	await page.keyboard.press('ControlOrMeta+z');
	await expect(editor.locator('p').first()).toHaveText(chapterText(2));
	await expect.poll(async () => (await report(page)).capture.edits).toEqual([]);
});

test('a backward jump preserves Redo across failed and canceled reads', async ({ page }) => {
	const editor = await open(page);
	await destination(page, 8).click();
	await expect(editor.locator('p')).toHaveText(chapterText(8));
	await editor.focus();
	await page.keyboard.insertText('Restore me. ');
	await page.keyboard.press('ControlOrMeta+z');
	await expect(editor.locator('p')).toHaveText(chapterText(8));
	const before = await report(page);
	expect(before.undo).toBe(0);
	expect(before.capture.edits).toEqual([]);

	await page.getByLabel('Hold next read').check();
	await destination(page, 4).click();
	await expectReads(page, [2, 8, 4]);
	await page.getByRole('button', { name: 'Cancel loading' }).click();
	await page.getByRole('button', { name: 'Release read' }).click();
	await expect.poll(() => report(page)).toEqual(before);

	await page.getByLabel('Hold next read').check();
	await destination(page, 4).click();
	await page.getByRole('button', { name: 'Fail read' }).click();
	await expect(page.getByRole('alert')).toHaveText('Chapter read failed.');
	await expect.poll(() => report(page)).toEqual(before);
	await expectReads(page, [2, 8, 4, 4]);

	await destination(page, 4).click();
	await expect.poll(async () => (await report(page)).window).toEqual([4, 8]);
	await expectReads(page, [2, 8, 4, 4, 4, 5, 6, 7]);
	await page.keyboard.press('ControlOrMeta+Shift+z');
	await expect(editor.locator('p').last()).toHaveText(`Restore me. ${chapterText(8)}`);
	const after = await report(page);
	expect(after.capture.outline).toEqual(outline);
	expect(after.capture.edits.map(({ id }) => id)).toEqual(['8']);
});

test('a failed range read retains the old selection', async ({ page }) => {
	const editor = await open(page);
	await editor.focus();
	await page.keyboard.press('Shift+ArrowRight');
	await expect.poll(async () => (await report(page)).selected).toBe('T');
	const before = await report(page);
	await page.getByLabel('Hold next read').check();
	await destination(page, 15).click({ modifiers: ['Shift'] });
	await page.getByRole('button', { name: 'Fail read' }).click();
	await expect(page.getByRole('alert')).toHaveText('Chapter read failed.');
	await expect.poll(() => report(page)).toEqual(before);
	await expectReads(page, [2, 3]);
});

test('Shift+Arrow waits at an unread boundary and can extend after the read', async ({ page }) => {
	const editor = await open(page);
	await page.getByLabel('Hold next read').check();
	await editor.evaluate((element) => {
		const text = element.querySelector('p')?.firstChild;
		if (!(text instanceof Text)) {
			throw new Error('Expected the loaded chapter text');
		}
		element.focus();
		window.getSelection()?.collapse(text, text.length);
	});
	await expect.poll(async () => (await report(page)).head).toBe(chapterText(2).length + 2);
	const before = await report(page);
	await page.keyboard.press('Shift+ArrowRight');
	await expectReads(page, [2, 3]);
	await expect.poll(() => report(page)).toEqual(before);
	await page.getByRole('button', { name: 'Release read' }).click();
	await expect(editor.locator('p')).toHaveText([chapterText(2), chapterText(3)]);
	await editor.focus();
	await page.keyboard.press('Shift+ArrowRight');
	await page.keyboard.press('Shift+ArrowRight');
	await expect.poll(async () => (await report(page)).selected.trim()).toBe('T');
	await page.keyboard.press('Delete');
	await expect.poll(async () => (await report(page)).capture.retired).toEqual(['3']);
	await page.keyboard.press('ControlOrMeta+z');
	await expect(editor.locator('p')).toHaveText([chapterText(2), chapterText(3)]);
});

async function openPaginatedDraftAtChapterEight(page: Page) {
	const editor = await open(page, true);
	await destination(page, 8).click();
	await expect(editor.locator('p')).toHaveText(chapterText(8, 22));
	await expectReads(page, [2, 8]);
	await editor.focus();
	await page.keyboard.insertText('Draft. ');
	const paragraph = editor.locator('p').filter({ hasText: 'Draft. Text of chapter 8.' });
	await expect(paragraph.locator('[data-stacked-page-gap]')).toHaveCount(1);
	await paragraph.evaluate((element) => {
		const text = element.firstChild;
		if (!(text instanceof Text) || !text.data.startsWith('Draft. ')) {
			throw new Error('Expected the draft text before the page gap');
		}
		window.getSelection()?.setBaseAndExtent(text, 6, text, 4);
	});
	await expect.poll(async () => (await report(page)).selected).toBe('t.');
	const viewport = page.locator('.viewport');
	await expect.poll(() => viewport.evaluate((element) => element.scrollTop)).toBe(0);
	await expect(paragraph).toBeInViewport();
	return { editor, paragraph, viewport };
}

async function expectSameViewportTop(paragraph: Locator, top: number): Promise<void> {
	await expect.poll(async () => Math.abs((await topInViewport(paragraph)) - top)).toBeLessThan(2);
}

test('scrolling up prepends one chapter and preserves the draft through page layout', async ({
	page,
}) => {
	const { editor, paragraph, viewport } = await openPaginatedDraftAtChapterEight(page);
	const before = await report(page);
	expect(before.undo).toBe(1);
	expect(before.capture.edits.map(({ id }) => id)).toEqual(['8']);
	const top = await topInViewport(paragraph);

	await page.getByRole('button', { name: 'Hold next layout' }).click();
	await page.getByLabel('Hold next read').check();
	await viewport.hover({ position: { x: 36, y: 96 } });
	await page.mouse.wheel(0, -120);
	await expectReads(page, [2, 8, 7]);
	const releaseRead = page.getByRole('button', { name: 'Release read' });
	await expect(releaseRead).toBeVisible();
	await viewport.hover({ position: { x: 36, y: 96 } });
	await page.mouse.wheel(0, -120);
	await page.mouse.wheel(0, -120);
	await expectReads(page, [2, 8, 7]);
	await expect(editor.locator('p')).toHaveCount(1);
	await expect.poll(() => report(page)).toEqual(before);
	await expectSameViewportTop(paragraph, top);

	await releaseRead.click();
	const previousText = chapterText(7, 22);
	const previous = editor.locator('p').first();
	await expect(editor.locator('p')).toHaveText([previousText, `Draft. ${chapterText(8, 22)}`]);
	const releaseLayout = page.getByRole('button', { name: 'Release layout' });
	await expect(releaseLayout).toBeVisible();
	await expectSameViewportTop(paragraph, top);
	await releaseLayout.click();
	await expect(previous.locator('[data-stacked-page-gap]')).toHaveCount(1);
	await expectSameViewportTop(paragraph, top);
	await expect(previous).not.toBeInViewport();

	await viewport.hover({ position: { x: 36, y: 96 } });
	await page.mouse.wheel(0, -120);
	await expect(previous).toBeInViewport();
	await expectReads(page, [2, 8, 7]);
	// The inserted paragraph adds two boundaries, plus one position for the chapter marker.
	const insertedSize = previousText.length + 3;
	await expect
		.poll(() => report(page))
		.toEqual({
			...before,
			window: [7, 8],
			anchor: before.anchor + insertedSize,
			head: before.head + insertedSize,
		});
	await editor.focus();
	await page.keyboard.press('ControlOrMeta+z');
	await expect(editor.locator('p')).toHaveText([previousText, chapterText(8, 22)]);
	await expect
		.poll(async () => (await report(page)).capture)
		.toEqual({
			outline,
			edits: [],
			retired: [],
		});
});

for (const outcome of ['failed', 'canceled'] as const) {
	test(`a ${outcome} prepend leaves the paginated draft and viewport unchanged`, async ({
		page,
	}) => {
		const { editor, paragraph, viewport } = await openPaginatedDraftAtChapterEight(page);
		const before = await report(page);
		const top = await topInViewport(paragraph);
		await page.getByLabel('Hold next read').check();
		await viewport.hover({ position: { x: 36, y: 96 } });
		await page.mouse.wheel(0, -120);
		await expectReads(page, [2, 8, 7]);

		const release = page.getByRole('button', { name: 'Release read' });
		if (outcome === 'failed') {
			await page.getByRole('button', { name: 'Fail read' }).click();
			await expect(page.getByRole('alert')).toHaveText('Chapter read failed.');
		} else {
			await page.getByRole('button', { name: 'Cancel loading' }).click();
			await release.click();
			await expect(page.getByRole('alert')).toHaveCount(0);
		}
		await expect(release).toBeHidden();
		await expectReads(page, [2, 8, 7]);
		await expect(editor.locator('p')).toHaveText([`Draft. ${chapterText(8, 22)}`]);
		await expect.poll(() => report(page)).toEqual(before);
		await expectSameViewportTop(paragraph, top);
	});
}

test('scrolling loads the neighbor in place without adding an Undo step', async ({ page }) => {
	const editor = await open(page);
	const before = await report(page);
	await page.getByLabel('Hold next read').check();
	await editor.hover();
	await page.mouse.wheel(0, 170);
	await expectReads(page, [2, 3]);
	const scrollTop = () => editor.evaluate((element) => element.parentElement!.scrollTop);
	const bottom = await editor.evaluate((element) => {
		const viewport = element.parentElement!;
		return viewport.scrollHeight - viewport.clientHeight;
	});
	expect(bottom).toBeGreaterThan(0);
	// Let the wheel reach the end of the original content before extending the scroll range.
	await expect.poll(scrollTop).toBe(bottom);
	const scrollBefore = await scrollTop();
	await page.getByRole('button', { name: 'Release read' }).click();
	await expect(editor.locator('p')).toHaveText([chapterText(2), chapterText(3)]);
	expect(await scrollTop()).toBe(scrollBefore);
	const after = await report(page);
	expect(after).toMatchObject({
		anchor: before.anchor,
		head: before.head,
		undo: 0,
		capture: before.capture,
	});
});
