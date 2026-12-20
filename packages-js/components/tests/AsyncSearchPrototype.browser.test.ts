import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '../../../e2e/fixtures/storybook';

const story = 'Components/Combobox/Async search';

test('preserves text and selection until the spinner replaces old results', async ({ page }) => {
	await page.visit(story, { debounceMs: 100, responseMs: 1200 });
	const start = new Date('2026-01-01T00:00:00Z');
	await page.clock.install({ time: start });
	await page.clock.pauseAt(new Date(start.getTime() + 1000));
	const input = page.getByRole('combobox', { name: 'Project' });
	const firstDraft = page.getByRole('option', { name: 'First Draft' });
	const selection = page.getByText(/^Selected project:/);
	const status = page.getByRole('status');
	const count = page.getByTestId('result-count');
	await input.press('ArrowDown');
	await expect(input).toHaveAttribute(
		'aria-activedescendant',
		(await firstDraft.getAttribute('id'))!,
	);
	await expect(count).toHaveText('5 results');
	const initialRowY = (await firstDraft.boundingBox())!.y;
	await input.fill('nots');
	await expect(status).toHaveText('');
	await expect(count).toHaveText('5 results');
	expect((await firstDraft.boundingBox())!.y).toBe(initialRowY);
	await expect(input).not.toHaveAttribute('aria-activedescendant');
	await input.press('ArrowDown');
	await expect(input).toHaveAttribute(
		'aria-activedescendant',
		(await firstDraft.getAttribute('id'))!,
	);
	await expect(firstDraft).toBeEnabled();
	await page.clock.runFor(99);
	await expect(firstDraft).toBeVisible();
	const loading = page.getByTestId('search-loading');
	await expect(loading).toBeHidden();
	await expect(status).toHaveText('');
	await page.clock.runFor(1);
	await expect(status).toHaveText('Loading results…');
	await expect(loading.locator('.spinner')).toBeVisible();
	await expect(input).not.toHaveAttribute('aria-activedescendant');
	await expect(firstDraft).toBeHidden();
	await input.press('Enter');
	await expect(input).toHaveValue('nots');
	await expect(selection).toHaveText('Selected project: First Draft');
	await expect(count).toBeHidden();
	await expect(loading).toHaveCSS('align-items', 'center');
	await expect(loading).toHaveCSS('justify-items', 'center');
	await expect(loading).toHaveCSS('padding-block-start', '10px');
	await expect(loading).toHaveCSS('padding-block-end', '10px');
	await input.fill('notes');
	await expect(loading).toBeHidden();
	await page.clock.runFor(1310);
	await expect(status).toHaveText('2 results.');
	await expect(count).toHaveText('2 results');
	await expect(loading).toBeHidden();
	await expect(input).toHaveValue('notes');
	await expect(input).toBeFocused();
	const notes = page.getByRole('option', { name: 'Chapter Notes' });
	await expect(notes).toBeVisible();
	await expect(input).not.toHaveAttribute('aria-activedescendant');
	await input.press('ArrowDown');
	await page.clock.resume();
	const results = await new AxeBuilder({ page }).include('#storybook-root').analyze();
	expect(results.violations).toEqual([]);
	await input.press('Enter');
	await expect(input).toHaveValue('Chapter Notes');
	await expect(selection).toHaveText('Selected project: Chapter Notes');
});

test('previous results can be selected by keyboard or pointer during debounce', async ({
	page,
}) => {
	await page.visit(story, { debounceMs: 350, responseMs: 200 });
	const start = new Date('2026-01-01T00:00:00Z');
	await page.clock.install({ time: start });
	await page.clock.pauseAt(new Date(start.getTime() + 1000));
	const input = page.getByRole('combobox', { name: 'Project' });
	await input.fill('notes');
	await input.press('ArrowDown');
	await input.press('ArrowDown');
	await input.press('Enter');
	await expect(input).toHaveValue('Second Draft');
	await input.press('ArrowDown');
	await input.fill('outline');
	await page.getByRole('option', { name: 'First Draft' }).click({ force: true });
	await expect(input).toHaveValue('First Draft');
	await page.clock.runFor(600);
	await expect(input).toHaveAttribute('aria-expanded', 'false');
	await expect(page.getByTestId('search-loading')).toBeHidden();
});

test('multiple selections stay visible when async results change', async ({ page }) => {
	await page.visit(story, { multiple: true, debounceMs: 100, responseMs: 200 });
	const start = new Date('2026-01-01T00:00:00Z');
	await page.clock.install({ time: start });
	await page.clock.pauseAt(new Date(start.getTime() + 1000));
	const input = page.getByRole('combobox', { name: 'Project' });
	const firstDraft = page.getByRole('button', { name: 'Remove First Draft' });
	await expect(firstDraft).toBeVisible();
	await input.fill('notes');
	await page.clock.runFor(100);
	await expect(page.getByTestId('search-loading')).toBeVisible();
	await expect(firstDraft).toBeVisible();
	await page.clock.runFor(200);
	const list = page.getByRole('listbox', { name: 'Projects' });
	await expect(list).toHaveAttribute('aria-multiselectable', 'true');
	await expect(list.getByRole('option', { name: 'First Draft' })).toBeHidden();
	await input.press('ArrowDown');
	await input.press('Enter');
	await expect(input).toHaveValue('notes');
	await expect(list.getByRole('option', { name: 'Chapter Notes' })).toHaveAttribute(
		'aria-selected',
		'true',
	);
	const notes = page.getByRole('button', { name: 'Remove Chapter Notes' });
	await expect(notes).toBeVisible();
	await input.fill('outline');
	await page.clock.runFor(300);
	await expect(list.getByRole('option', { name: 'Outline' })).toBeVisible();
	await expect(firstDraft).toBeVisible();
	await expect(notes).toBeVisible();
	await input.evaluate((element: HTMLInputElement) => element.setSelectionRange(0, 0));
	await input.press('ArrowLeft');
	await expect(notes).toBeFocused();
	await notes.press('ArrowLeft');
	await expect(firstDraft).toBeFocused();
	await firstDraft.press('Delete');
	await expect(firstDraft).toBeHidden();
	await expect(notes).toBeFocused();
	await expect(input).toHaveValue('outline');
	await page.clock.resume();
	const results = await new AxeBuilder({ page }).include('#storybook-root').analyze();
	expect(results.violations).toEqual([]);
});

test('clearing the query cancels the debounce and starts loading immediately', async ({ page }) => {
	await page.visit(story, {
		debounceMs: 350,
		responseMs: 200,
	});
	const start = new Date('2026-01-01T00:00:00Z');
	await page.clock.install({ time: start });
	await page.clock.pauseAt(new Date(start.getTime() + 1000));
	const input = page.getByRole('combobox', { name: 'Project' });
	await input.fill('notes');
	const loading = page.getByTestId('search-loading');
	await expect(loading).toBeHidden();
	await input.fill('');
	await expect(loading).toBeVisible();
	await page.clock.runFor(200);
	await expect(page.getByTestId('result-count')).toHaveText('5 results');
	await expect(loading).toBeHidden();
	await page.clock.runFor(550);
	await expect(input).toHaveValue('');
	await expect(page.getByTestId('result-count')).toHaveText('5 results');
});
