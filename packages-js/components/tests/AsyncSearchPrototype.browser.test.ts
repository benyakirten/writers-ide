import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '../../../e2e/fixtures/storybook';

const variants = [
	{ story: 'Prototypes/Async search/Hide previous', keepPrevious: false },
	{ story: 'Prototypes/Async search/Keep previous', keepPrevious: true },
] as const;

for (const { story, keepPrevious } of variants) {
	test(`${story}: preserves text and selection while old results are unavailable`, async ({
		page,
	}) => {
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
		await input.press('Enter');
		await expect(input).toHaveValue('nots');
		await expect(selection).toHaveText('Selected project: First Draft');
		await expect(firstDraft).toBeVisible();
		await expect(firstDraft).toHaveAttribute('aria-disabled', 'true');
		await page.getByRole('option', { name: 'Second Draft' }).dispatchEvent('click');
		await expect(selection).toHaveText('Selected project: First Draft');
		await page.clock.runFor(599);
		await expect(firstDraft).toBeVisible();
		const loading = page.getByTestId('search-loading');
		await expect(loading).toBeHidden();
		await expect(status).toHaveText('');
		await page.clock.runFor(1);
		await expect(status).toHaveText('Loading results…');
		await expect(loading.locator('.spinner')).toBeVisible();
		if (keepPrevious) {
			await expect(firstDraft).toBeVisible();
			await expect(count).toHaveText('5 results');
		} else {
			await expect(firstDraft).toBeHidden();
			await expect(count).toBeHidden();
		}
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
}

test('clearing the query cancels the debounce and starts loading immediately', async ({ page }) => {
	await page.visit('Prototypes/Async search/Hide previous', {
		debounceMs: 350,
		responseMs: 200,
		loadingDelay: 0,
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

for (const loadingDelay of [0, 500]) {
	test(`short request shows the indicator only with a zero delay (delay: ${loadingDelay})`, async ({
		page,
	}) => {
		await page.visit('Prototypes/Async search/Hide previous', {
			debounceMs: 100,
			responseMs: 200,
			loadingDelay,
		});
		const start = new Date('2026-01-01T00:00:00Z');
		await page.clock.install({ time: start });
		await page.clock.pauseAt(new Date(start.getTime() + 1000));
		await page.getByRole('combobox', { name: 'Project' }).fill('notes');
		const loading = page.getByTestId('search-loading');
		await expect(loading).toBeHidden();
		const previous = page.getByRole('option', { name: 'First Draft' });
		await expect(previous).toBeVisible();
		await page.clock.runFor(100);
		if (loadingDelay === 0) {
			await expect(loading).toBeVisible();
			await expect(previous).toBeHidden();
		} else {
			await expect(loading).toBeHidden();
			await expect(previous).toBeVisible();
		}
		await page.clock.runFor(700);
		await expect(loading).toBeHidden();
		await expect(page.getByRole('status')).toHaveText('2 results.');
		await expect(previous).toBeHidden();
	});
}
