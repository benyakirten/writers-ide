import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '../../../e2e/fixtures/storybook';

const story = 'Components/Combobox/Async search';

test('scrolling to the bottom appends results without replacing the current page', async ({
	page,
}) => {
	await page.visit(story, { multiple: true, pageSize: 5, responseMs: 600 });
	const input = page.getByRole('combobox', { name: 'Project' });
	const count = page.getByTestId('result-count');
	const viewport = page.getByTestId('search-viewport');
	const loadMore = page.getByTestId('load-more');
	await input.focus();
	await expect(count).toHaveText('5 results');
	await expect(loadMore).toBeHidden();
	await viewport.evaluate((element) => {
		element.scrollTop = element.scrollHeight;
	});
	await expect(loadMore).toBeVisible();
	await expect(page.getByRole('status')).toHaveText('Loading more results…');
	const outline = page.getByRole('option', { name: 'Outline', exact: true });
	await outline.click();
	await expect(page.getByRole('button', { name: 'Remove Outline' })).toBeVisible();
	const scrollTop = await viewport.evaluate((element) => element.scrollTop);
	expect(scrollTop).toBeGreaterThan(0);
	await expect(count).toHaveText('10 results');
	await expect(loadMore).toBeHidden();
	expect(await viewport.evaluate((element) => element.scrollTop)).toBe(scrollTop);
	await expect(outline).toHaveAttribute('aria-selected', 'true');
	await expect(input).toBeFocused();

	await viewport.evaluate((element) => {
		element.scrollTop = element.scrollHeight;
	});
	await expect(count).toHaveText('12 results');
	await expect(page.getByTestId('search-end')).toBeHidden();
	await expect(loadMore).toBeHidden();
	const results = await new AxeBuilder({ page }).include('#storybook-root').analyze();
	expect(results.violations).toEqual([]);
});

test('loads enough pages to fill a popup that is initially too short to scroll', async ({
	page,
}) => {
	await page.visit(story, { pageSize: 2, responseMs: 150 });
	await page.getByRole('combobox', { name: 'Project' }).focus();
	await expect(page.getByTestId('result-count')).toHaveText('6 results');
	await expect(page.getByTestId('load-more')).toBeHidden();
	const viewport = page.getByTestId('search-viewport');
	const scroll = await viewport.evaluate((element) => ({
		top: element.scrollTop,
		overflow: element.scrollHeight - element.clientHeight,
	}));
	expect(scroll.top).toBe(0);
	expect(scroll.overflow).toBeGreaterThan(0);
});

test('keyboard navigation loads more and a new search cancels the pending page', async ({
	page,
}) => {
	await page.visit(story, { pageSize: 5, debounceMs: 100, responseMs: 600 });
	const input = page.getByRole('combobox', { name: 'Project' });
	await input.press('ArrowUp');
	const last = page.getByRole('option', { name: 'Outline', exact: true });
	await expect(input).toHaveAttribute('aria-activedescendant', (await last.getAttribute('id'))!);
	await expect(page.getByTestId('load-more')).toBeVisible();
	await input.fill('notes');
	await expect(page.getByTestId('load-more')).toBeHidden();
	await expect(page.getByTestId('search-loading')).toBeVisible();
	await expect(page.getByTestId('result-count')).toHaveText('2 results');
	await expect(page.getByRole('option', { name: 'Chapter Notes' })).toBeVisible();
	await expect(page.getByRole('option', { name: 'Character Sheet' })).toBeHidden();
	await expect(input).toBeFocused();
});
