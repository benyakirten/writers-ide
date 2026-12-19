import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '../../../e2e/fixtures/storybook';

const stories = ['Components/Select/Multiple', 'Components/Combobox/Multiple'] as const;

for (const story of stories) {
	test(`${story}: toggles options, renders custom chips, and keeps one Tab stop`, async ({
		page,
	}) => {
		await page.visit(story);
		const picker = page.getByRole('combobox', { name: 'Project' });
		const list = page.getByRole('listbox', { name: 'Project' });
		const next = page.getByRole('textbox', { name: 'Next field' });
		await picker.press('ArrowDown');
		await picker.press('ArrowDown');
		await picker.press('ArrowDown');
		await expect(list).toHaveAttribute('aria-multiselectable', 'true');
		const featured = list.getByRole('option', { name: /Project 3\s*\(featured\)/ });
		await picker.press('Enter');
		await expect(featured).toHaveAttribute('aria-selected', 'true');
		await expect(picker).toBeFocused();
		await expect(picker).toHaveAccessibleDescription('Project 1, Project 3');
		const chip = page.getByRole('button', { name: 'Remove Project 3' });
		await expect(chip.locator('strong')).toHaveText('Project 3');
		const results = await new AxeBuilder({ page }).include('#storybook-root').analyze();
		expect(results.violations).toEqual([]);

		await picker.press('Enter');
		await expect(featured).toHaveAttribute('aria-selected', 'false');
		await expect(chip).toBeHidden();
		await featured.click();
		await expect(chip).toBeVisible();
		await picker.press('ArrowLeft');
		await expect(chip).toBeFocused();
		await expect(picker).not.toHaveAttribute('aria-activedescendant');
		await chip.press('ArrowLeft');
		const firstChip = page.getByRole('button', { name: 'Remove Project 1' });
		await expect(firstChip).toBeFocused();
		await firstChip.press('Delete');
		await expect(chip).toBeFocused();
		await expect(page.getByText('Selection: project-3', { exact: true })).toBeVisible();
		await chip.press('Tab');
		await expect(next).toBeFocused();
		await expect(list).toBeHidden();
		await next.press('Shift+Tab');
		await expect(picker).toBeFocused();
		await picker.press('ArrowLeft');
		await expect(chip).toBeFocused();
		await chip.press('Shift+Tab');
		await expect(page.getByRole('textbox', { name: 'Previous field' })).toBeFocused();
		await chip.click();
		await expect(chip).toBeHidden();
		await expect(picker).toBeFocused();
		await expect(page.getByText('Selection: none', { exact: true })).toBeVisible();
	});

	test(`${story}: read-only chips cannot be removed`, async ({ page }) => {
		await page.visit(story, { readonly: true });
		const picker = page.getByRole('combobox', { name: 'Project' });
		await picker.press('ArrowLeft');
		const chip = page.getByRole('button', { name: 'Project 1' });
		await expect(chip).toBeFocused();
		await expect(chip).toHaveAttribute('aria-disabled', 'true');
		await chip.press('Backspace');
		await chip.press('Enter');
		await expect(page.getByText('Selection: project-1', { exact: true })).toBeVisible();
	});
}

test('searchable multiple picker renders custom empty content and preserves the query on selection', async ({
	page,
}) => {
	await page.visit('Components/Combobox/Multiple');
	const input = page.getByRole('combobox', { name: 'Project' });
	await input.fill('unmatched');
	await expect(page.getByRole('option', { name: 'No projects match' }).locator('em')).toBeVisible();
	await input.fill('Project 1000');
	await input.press('ArrowDown');
	await input.press('Enter');
	await expect(input).toHaveValue('Project 1000');
	await expect(page.getByRole('option', { name: 'Project 1000' })).toHaveAttribute(
		'aria-selected',
		'true',
	);
	await expect(page.getByText('Selection: project-1, project-1000', { exact: true })).toBeVisible();
});
