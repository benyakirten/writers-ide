import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '../../../e2e/fixtures/storybook';

const story = 'Components/Select/Projects';

test('reaches virtual options without moving focus or committing selection early', async ({
	page,
}) => {
	await page.visit(story, { disableSecond: true });
	const select = page.getByRole('combobox', { name: 'Project' });
	const selection = page.getByText(/^Selection:/);
	await select.press('ArrowDown');
	const list = page.getByRole('listbox', { name: 'Project' });
	await expect(list.getByRole('option', { name: 'Project 1', exact: true })).toHaveAttribute(
		'aria-selected',
		'true',
	);
	await expect(list.getByRole('option', { name: 'Project 2', exact: true })).toHaveAttribute(
		'aria-disabled',
		'true',
	);
	const highlighted = list.getByRole('option', { name: 'Project 3', exact: true });
	await expect(highlighted).toHaveClass(/highlighted/);
	await expect(highlighted).toHaveAttribute('aria-selected', 'false');
	await expect(list.getByRole('option', { name: 'Project 1000', exact: true })).toHaveCount(0);
	await select.press('ArrowDown');
	await expect(select).toHaveAttribute(
		'aria-activedescendant',
		(await highlighted.getAttribute('id')) ?? 'missing-id',
	);
	await select.press('End');
	const last = list.getByRole('option', { name: 'Project 1000', exact: true });
	await expect(last).toBeInViewport();
	await expect(last).toHaveAttribute('aria-posinset', '1000');
	await expect(last).toHaveAttribute('aria-setsize', '1000');
	await expect(select).toHaveAttribute(
		'aria-activedescendant',
		(await last.getAttribute('id')) ?? 'missing-id',
	);
	await expect(select).toBeFocused();
	await expect(selection).toHaveText('Selection: project-1');
	expect(await list.getByRole('option').count()).toBeLessThan(20);
	const results = await new AxeBuilder({ page }).include('#storybook-root').analyze();
	expect(results.violations).toEqual([]);

	await select.press('Enter');
	await expect(selection).toHaveText('Selection: project-1000');
	await expect(list).toBeHidden();
	await select.press('ArrowDown');
	await expect(last).toBeInViewport();
	await select.press('Home');
	await select.press('Tab');
	await expect(page.getByRole('textbox', { name: 'Next field' })).toBeFocused();
	await expect(list).toBeHidden();
	await expect(selection).toHaveText('Selection: project-1000');
});

test('clears the ARIA reference when scrolling unmounts an option and supports pointer selection', async ({
	page,
}) => {
	await page.visit(story, { initialSelection: 1000 });
	const select = page.getByRole('combobox', { name: 'Project' });
	const list = page.getByRole('listbox', { name: 'Project' });
	await select.press('Enter');
	const last = list.getByRole('option', { name: 'Project 1000', exact: true });
	await expect(select).toHaveAttribute('aria-activedescendant', (await last.getAttribute('id'))!);
	await list.evaluate((element) => {
		element.scrollTop = 0;
	});
	await expect(select).not.toHaveAttribute('aria-activedescendant');
	await expect(list.getByRole('option', { name: 'Project 1000', exact: true })).toHaveCount(0);
	await list.getByRole('option', { name: 'Project 3', exact: true }).click();
	await expect(page.getByText('Selection: project-3')).toBeVisible();
	await expect(select).toBeFocused();
	await expect(list).toBeHidden();
});

test('read-only select allows inspection but never commits a new value', async ({ page }) => {
	await page.visit(story, { readonly: true });
	const select = page.getByRole('combobox', { name: 'Project' });
	await expect(select).toHaveAttribute('aria-readonly', 'true');
	await select.press('ArrowDown');
	const list = page.getByRole('listbox', { name: 'Project' });
	await expect(list).toHaveAttribute('aria-readonly', 'true');
	await select.press('ArrowDown');
	const other = list.getByRole('option', { name: 'Project 2', exact: true });
	await expect(select).toHaveAttribute(
		'aria-activedescendant',
		(await other.getAttribute('id')) ?? 'missing-id',
	);
	await select.press('Enter');
	await select.press('Space');
	await other.click();
	await expect(list.getByRole('option', { selected: true })).toHaveText(/Project 1/);
	await expect(page.getByText('Selection: project-1')).toBeVisible();
	const results = await new AxeBuilder({ page }).include('#storybook-root').analyze();
	expect(results.violations).toEqual([]);
	await select.press('Escape');
	await expect(list).toBeHidden();
	await expect(select).toBeFocused();
});

test('renders a custom selected label while keeping the picker accessible name', async ({
	page,
}) => {
	await page.visit(story, { custom: true });
	const select = page.getByRole('combobox', { name: 'Project' });
	await expect(select.locator('strong')).toHaveText('Project 1');
	await select.press('ArrowDown');
	await select.press('ArrowDown');
	await select.press('Enter');
	await expect(select.locator('strong')).toHaveText('Project 2');
});

test('handles empty options without publishing an active descendant', async ({ page }) => {
	await page.visit(story, { count: 0, initialSelection: 0 });
	const select = page.getByRole('combobox', { name: 'Project' });
	await select.press('Enter');
	const empty = page.getByRole('option', { name: 'No projects' });
	await expect(empty).toHaveAttribute('aria-disabled', 'true');
	await expect(select).not.toHaveAttribute('aria-activedescendant');
	await select.press('Escape');
	await expect(select).toBeFocused();
	await expect(empty).toBeHidden();
});
