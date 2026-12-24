import { expect, test, type Locator, type Page } from '@playwright/test';

type Block = { type: string; content?: { text: string; marks?: { type: string }[] }[] };
type Report = {
	chapters: { id: string; title: string; blocks: Block[] }[];
	undo: number;
	redo: number;
};

async function report(page: Page): Promise<Report> {
	const output = page.getByTestId('manuscript-report');
	await expect(output).not.toBeEmpty();
	return JSON.parse(await output.innerText());
}

async function openFixture(page: Page) {
	await page.goto('/?case=manuscript-boundary');
	return page.getByRole('textbox', { name: 'Manuscript' });
}

async function placeCaret(block: Locator, edge: 'start' | 'end'): Promise<void> {
	await block.evaluate((element, edge) => {
		const text = element.querySelector('strong, em')?.firstChild;
		if (!text) {
			throw new Error('Expected marked text');
		}
		element.closest<HTMLElement>('[contenteditable]')?.focus();
		window.getSelection()?.collapse(text, edge === 'start' ? 0 : text.textContent?.length);
	}, edge);
}

async function expectUndoRedo(page: Page, original: Report, changed: Report): Promise<void> {
	await page.keyboard.press('ControlOrMeta+z');
	await expect.poll(() => report(page)).toEqual({ ...original, redo: 1 });
	await page.keyboard.press('ControlOrMeta+Shift+z');
	await expect.poll(() => report(page)).toEqual(changed);
}

for (const { key, paragraph, edge } of [
	{ key: 'Delete', paragraph: 0, edge: 'end' },
	{ key: 'Backspace', paragraph: 1, edge: 'start' },
] as const) {
	test(`${key} removes the adjacent chapter boundary as one undoable edit`, async ({ page }) => {
		const editor = await openFixture(page);
		const original = await report(page);
		await placeCaret(editor.locator('p').nth(paragraph), edge);
		await page.keyboard.press(key);
		await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
		const changed = await report(page);
		const [first, second] = original.chapters;
		expect(changed).toEqual({
			chapters: [{ ...first, blocks: [...first.blocks, ...second.blocks] }],
			undo: 1,
			redo: 0,
		});
		await expectUndoRedo(page, original, changed);
	});
}

for (const action of ['Delete', 'replace', 'paste'] as const) {
	test(`${action} across the boundary keeps the unselected prose and explicit break`, async ({
		page,
	}) => {
		const editor = await openFixture(page);
		const original = await report(page);
		await editor.evaluate((element) => {
			const left = element.querySelector('strong')!.firstChild!;
			const right = element.querySelector('em')!.firstChild!;
			element.focus();
			window
				.getSelection()
				?.setBaseAndExtent(left, 'Keep this left; '.length, right, 'cut here; '.length);
		});
		await expect
			.poll(() => page.evaluate(() => window.getSelection()?.toString()))
			.toContain('cut here;');
		if (action === 'replace') {
			await page.keyboard.insertText('NEW ');
		} else if (action === 'paste') {
			await editor.evaluate((element) => {
				const clipboardData = new DataTransfer();
				clipboardData.setData('text/plain', 'NEW ');
				element.dispatchEvent(
					new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }),
				);
			});
		} else {
			await page.keyboard.press(action);
		}
		await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
		await expect(editor.locator('p').first()).toHaveText(
			`Keep this left; ${action === 'Delete' ? '' : 'NEW '}keep this right`,
		);
		await expect(editor.locator('strong')).toContainText('Keep this left;');
		await expect(editor.locator('em')).toHaveText('keep this right');
		const changed = await report(page);
		expect(changed.chapters.map((chapter) => chapter.id)).toEqual(['chapter-one']);
		expect(changed.chapters[0].blocks.slice(-2)).toEqual(original.chapters[1].blocks.slice(-2));
		expect(changed.undo).toBe(1);
		await expectUndoRedo(page, original, changed);
	});
}

test('deleting an explicit page break leaves the chapter boundary intact', async ({ page }) => {
	const editor = await openFixture(page);
	await placeCaret(editor.locator('p').nth(1), 'end');
	await page.keyboard.press('Delete');
	await expect(editor.getByRole('separator', { name: 'Explicit page break' })).toHaveCount(0);
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(1);
	expect((await report(page)).chapters.map((chapter) => chapter.id)).toEqual([
		'chapter-one',
		'chapter-two',
	]);
});
