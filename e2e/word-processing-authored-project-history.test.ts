import { expect, test, type Page } from '@playwright/test';

type Snapshot = {
	authored: string;
	displayed: string;
	notes: { id: string; text: string }[];
	undo: number;
	redo: number;
	pages: number;
	width: number;
	overflowing: number;
	selection: {
		text: string;
		reversed: boolean;
		crossesPage: boolean;
		empty: boolean;
		beforeCaret: string | null;
		beforeCaretLink: string | null;
	};
};

async function inspect(page: Page): Promise<Snapshot> {
	const output = page.getByTestId('authored-project-history-result');
	await expect(output).not.toHaveText('');
	return JSON.parse((await output.textContent()) ?? '');
}

function click(page: Page, name: string) {
	return page.getByRole('button', { name, exact: true }).click();
}

test.beforeEach(async ({ page }) => {
	await page.goto('/?case=authored-project-history');
});

test('the project undoes text and its note together and redoes both after reflow', async ({
	page,
}) => {
	await click(page, 'Select across an automatic page boundary');
	const original = await inspect(page);
	expect(original.width).toBe(520);
	expect(original.overflowing).toBe(0);
	expect(original.selection).toMatchObject({ reversed: true, crossesPage: true, empty: false });
	expect(original.selection.text).toHaveLength(8);
	await click(page, 'Replace and add linked note');
	const edited = await inspect(page);
	expect(edited.authored).not.toBe(original.authored);
	expect(edited.authored).toBe(edited.displayed);
	expect(edited.notes.map(({ id }) => id)).toEqual(['research-1']);
	expect(edited.undo).toBe(1);
	expect(edited.redo).toBe(0);
	expect(edited.selection).toMatchObject({ empty: true, beforeCaretLink: '#research-1' });
	await expect(page.locator('.ProseMirror a[href="#research-1"]').first()).toBeVisible();

	const notePanel = page.getByRole('region', { name: 'Project notes' });
	await notePanel.getByRole('button', { name: 'Add note only' }).focus();
	await page.keyboard.press('ControlOrMeta+z');
	const undone = await inspect(page);
	expect(undone.authored).toBe(original.authored);
	expect(undone.displayed).toBe(original.authored);
	expect(undone.notes).toEqual([]);
	expect(undone.selection).toEqual(original.selection);
	expect(undone.undo).toBe(0);
	expect(undone.redo).toBe(1);
	await expect(page.locator('.ProseMirror a[href="#research-1"]')).toHaveCount(0);
	await expect(notePanel.getByText('Check the harbor map.')).toHaveCount(0);

	await click(page, 'Use narrower pages');
	const narrower = await inspect(page);
	expect(narrower.width).toBe(280);
	expect(narrower.pages).toBeGreaterThan(undone.pages);
	expect(narrower.authored).toBe(undone.authored);
	expect(narrower.displayed).toBe(undone.authored);
	expect(narrower.selection.text).toBe(original.selection.text);
	expect(narrower.selection.reversed).toBe(true);
	expect(narrower.redo).toBe(1);
	expect(narrower.overflowing).toBe(0);

	await page.keyboard.press('ControlOrMeta+Shift+z');
	const redone = await inspect(page);
	expect(redone.authored).toBe(edited.authored);
	expect(redone.displayed).toBe(edited.authored);
	expect(redone.notes).toEqual(edited.notes);
	expect(redone.width).toBe(280);
	expect(redone.overflowing).toBe(0);
	expect(redone.selection).toMatchObject({ empty: true, beforeCaretLink: '#research-1' });
	expect(redone.undo).toBe(1);
	expect(redone.redo).toBe(0);
	await expect(notePanel.getByText('Check the harbor map.')).toBeVisible();
});

test('a project note can be undone and redone without changing the editor document', async ({
	page,
}) => {
	const initial = await inspect(page);
	await click(page, 'Add note only');
	const edited = await inspect(page);
	expect(edited.notes.map(({ id }) => id)).toEqual(['research-only']);
	expect(edited.displayed).toBe(initial.displayed);
	expect(edited.selection).toEqual(initial.selection);
	await click(page, 'Undo project action');
	const undone = await inspect(page);
	expect(undone.notes).toEqual([]);
	expect(undone.displayed).toBe(initial.displayed);
	expect(undone.redo).toBe(1);
	await click(page, 'Redo project action');
	const redone = await inspect(page);
	expect(redone.notes).toEqual(edited.notes);
	expect(redone.authored).toBe(initial.authored);
	expect(redone.selection).toEqual(initial.selection);
});
