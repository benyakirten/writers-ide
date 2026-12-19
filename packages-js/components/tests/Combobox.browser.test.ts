import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '../../../e2e/fixtures/storybook';

const story = 'Components/Combobox/Projects';

test('filters local options without committing typed text and keeps focus in the input', async ({
	page,
}) => {
	await page.visit(story);
	const input = page.getByRole('combobox', { name: 'Project' });
	const list = page.getByRole('listbox', { name: 'Project' });
	await expect(input).toHaveValue('Project 1');
	await input.focus();
	await page.keyboard.type('pROJECT 1000');
	await expect(input).toHaveValue('pROJECT 1000');
	const match = list.getByRole('option', { name: 'Project 1000', exact: true });
	await expect(match).toHaveAttribute('aria-setsize', '1');
	await expect(input).not.toHaveAttribute('aria-activedescendant');
	await input.press('Enter');
	await expect(page.getByText('Selection: project-1', { exact: true })).toBeVisible();
	await input.press('ArrowDown');
	await expect(input).toHaveAttribute(
		'aria-activedescendant',
		(await match.getAttribute('id')) ?? 'missing-id',
	);
	await expect(input).toBeFocused();
	await expect(match).toHaveCSS('background-color', 'rgb(30, 64, 175)');
	await expect(match).toHaveCSS('color', 'rgb(255, 255, 255)');
	const results = await new AxeBuilder({ page }).include('#storybook-root').analyze();
	expect(results.violations).toEqual([]);
	await input.press('Enter');
	await expect(list).toBeHidden();
	await expect(input).toHaveValue('Project 1000');
	await expect(page.getByText('Selection: project-1000', { exact: true })).toBeVisible();
});

test('reopens at the offscreen selection and Escape restores the previous value after no matches', async ({
	page,
}) => {
	await page.visit(story, { initialSelection: 1000 });
	const input = page.getByRole('combobox', { name: 'Project' });
	const list = page.getByRole('listbox', { name: 'Project' });
	await input.press('ArrowDown');
	const selected = list.getByRole('option', { selected: true });
	await expect(selected).toBeInViewport();
	await expect(selected).toHaveAttribute('aria-posinset', '1000');
	await input.fill('No matching project');
	await expect(list.getByText('No projects')).toBeVisible();
	await expect(input).not.toHaveAttribute('aria-activedescendant');
	await input.press('Escape');
	await expect(list).toBeHidden();
	await expect(input).toHaveValue('Project 1000');
	await expect(input).toBeFocused();
	await input.fill('Project 3');
	await input.press('ArrowLeft');
	await input.press('X');
	await expect(input).toHaveValue('Project X3');
	await input.press('Tab');
	await expect(page.getByRole('textbox', { name: 'Next field' })).toBeFocused();
	await expect(list).toBeHidden();
	await expect(input).toHaveValue('Project 1000');
});

test('read-only combobox preserves its text and selected value', async ({ page }) => {
	await page.visit(story, { readonly: true });
	const input = page.getByRole('combobox', { name: 'Project' });
	await expect(input).toHaveAttribute('readonly', '');
	await input.focus();
	await page.keyboard.type('Other');
	await expect(input).toHaveValue('Project 1');
	await input.press('ArrowDown');
	await input.press('ArrowDown');
	await input.press('Enter');
	await page.getByRole('option', { name: 'Project 3', exact: true }).click();
	await expect(input).toHaveValue('Project 1');
	await expect(page.getByText('Selection: project-1', { exact: true })).toBeVisible();
});
