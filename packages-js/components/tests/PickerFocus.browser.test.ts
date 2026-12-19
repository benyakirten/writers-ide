import { expect, test } from '../../../e2e/fixtures/storybook';

const stories = ['Components/Select/Projects', 'Components/Combobox/Projects'] as const;

for (const story of stories) {
	test(`${story}: exposes the enabled second option and clears active focus when closed`, async ({
		page,
	}) => {
		await page.visit(story, { count: 4 });
		const picker = page.getByRole('combobox', { name: 'Project' });
		const listId = await picker.getAttribute('aria-controls');
		expect(listId).toBeTruthy();
		const list = page.locator(`[id="${listId}"]`);
		await expect(list).toBeHidden();
		await expect(list).toBeAttached();

		await picker.press('ArrowDown');
		await picker.press('ArrowDown');
		const second = list.getByRole('option', { name: 'Project 2', exact: true });
		const secondId = await second.getAttribute('id');
		expect(secondId).toBeTruthy();
		await expect(picker).toHaveAttribute('aria-activedescendant', secondId!);
		await picker.press('Enter');
		await expect(page.getByText('Selection: project-2', { exact: true })).toBeVisible();
		await expect(picker).not.toHaveAttribute('aria-activedescendant');
		await expect(list).toBeHidden();
		await expect(list).toBeAttached();

		await picker.press('ArrowDown');
		await list.getByRole('option', { name: 'Project 1', exact: true }).click();
		await picker.press('ArrowDown');
		await expect(second).toHaveAttribute('id', secondId!);
		await second.click();
		await expect(page.getByText('Selection: project-2', { exact: true })).toBeVisible();
		await expect(picker).toBeFocused();
		await expect(picker).not.toHaveAttribute('aria-activedescendant');
		await expect(list).toBeHidden();
	});
}

test('keeps the controlled listbox mounted when the browser has no Popover API', async ({
	page,
}) => {
	await page.addInitScript(() => {
		Object.defineProperty(HTMLElement.prototype, 'showPopover', { value: undefined });
	});
	await page.visit('Components/Select/Projects', { count: 4 });
	const picker = page.getByRole('combobox', { name: 'Project' });
	const id = await picker.getAttribute('aria-controls');
	const list = page.locator(`[id="${id}"]`);
	const original = await list.elementHandle();
	await picker.press('ArrowDown');
	await expect(list).toBeVisible();
	await picker.press('Escape');
	await expect(list).toBeHidden();
	await expect(list).toBeAttached();
	expect(await original!.evaluate((node) => node.isConnected)).toBe(true);
	await picker.press('ArrowDown');
	await expect(list).toBeVisible();
	await expect(picker).toHaveAttribute('aria-activedescendant', /-option-/);
});

test('combobox keeps option identity when filtering changes its row index', async ({ page }) => {
	await page.visit('Components/Combobox/Projects', { count: 4 });
	const picker = page.getByRole('combobox', { name: 'Project' });
	await picker.press('ArrowDown');
	const second = page.getByRole('option', { name: 'Project 2', exact: true });
	const id = await second.getAttribute('id');
	await expect(second).toHaveAttribute('aria-posinset', '2');
	await picker.fill('Project 2');
	await expect(second).toHaveAttribute('aria-posinset', '1');
	await expect(second).toHaveAttribute('id', id!);
	await picker.press('ArrowDown');
	await expect(picker).toHaveAttribute('aria-activedescendant', id!);
});
