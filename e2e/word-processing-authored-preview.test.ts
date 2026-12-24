import { expect, test, type Page } from '@playwright/test';
import chapter from './fixtures/word-processing/authored-preview-chapter.json' with { type: 'json' };

type Report = {
	snapshot: string;
	undo: number;
	redo: number;
	pages: number;
	saved?: string;
};

async function inspect(page: Page): Promise<Report> {
	const output = page.getByTestId('authored-preview-report');
	await expect(output).not.toBeEmpty();
	return JSON.parse((await output.textContent()) ?? 'null');
}

test('authored keyboard editing and history stay independent of measured page previews', async ({
	page,
}) => {
	await page.goto('/?case=authored-preview');
	const authored = page.getByRole('region', { name: 'Authored chapter' });
	const preview = page.getByRole('region', { name: 'Page preview' });
	await expect(authored.locator('.ProseMirror')).toHaveAttribute('contenteditable', 'true');
	await expect(preview.locator('.ProseMirror')).toHaveAttribute('contenteditable', 'false');
	const baseline = await inspect(page);
	expect(JSON.parse(baseline.snapshot)).toEqual(chapter);
	expect(baseline).toMatchObject({ undo: 0, redo: 0 });

	const heading = authored.getByRole('heading', { name: 'Harbor approach' });
	await heading.click();
	await heading.evaluate((element) => {
		window.getSelection()?.collapse(element, element.childNodes.length);
	});
	await page.keyboard.press('Enter');
	const expectedEdit = {
		...chapter,
		content: [
			chapter.content[0],
			{ type: 'paragraph', attrs: { indent: 1, align: 'start' } },
			...chapter.content.slice(1),
		],
	};
	const wide = await inspect(page);
	expect(JSON.parse(wide.snapshot)).toEqual(expectedEdit);
	expect(wide).toMatchObject({ undo: 1, redo: 0 });
	await expect(preview.locator('h2 + p + blockquote')).toHaveCount(1);

	await page.getByRole('button', { name: 'Narrow preview' }).click();
	const narrow = await inspect(page);
	expect(narrow.pages).toBeGreaterThan(wide.pages);
	expect(narrow).toMatchObject({ snapshot: wide.snapshot, undo: 1, redo: 0 });

	await page.getByRole('button', { name: 'Undo edit' }).click();
	expect(await inspect(page)).toMatchObject({ snapshot: baseline.snapshot, undo: 0, redo: 1 });
	await expect(preview.locator('h2 + blockquote')).toHaveCount(1);
	await page.getByRole('button', { name: 'Redo edit' }).click();
	expect(await inspect(page)).toEqual(narrow);
	await expect(preview.locator('h2 + p + blockquote')).toHaveCount(1);

	await page.getByRole('button', { name: 'Save snapshot' }).click();
	expect((await inspect(page)).saved).toBe(wide.snapshot);
	await page.getByRole('button', { name: 'Undo edit' }).click();
	expect(await inspect(page)).toMatchObject({ snapshot: baseline.snapshot, saved: wide.snapshot });
	await page.getByRole('button', { name: 'Wide preview' }).click();
	await page.getByRole('button', { name: 'Reopen snapshot' }).click();
	expect(await inspect(page)).toMatchObject({
		snapshot: wide.snapshot,
		saved: wide.snapshot,
		undo: 0,
		redo: 0,
		pages: wide.pages,
	});
	await expect(preview.locator('h2 + p + blockquote')).toHaveCount(1);
	await expect(preview.getByRole('img', { name: 'Harbor chart' })).toHaveAttribute(
		'title',
		'North inlet',
	);
	await expect(preview.locator('.prosemirror-page-end')).toHaveCount(1);
	await expect(preview.locator('.prosemirror-page').last()).toContainText(
		'The next passage starts here.',
	);
});
