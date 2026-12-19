import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '../../../e2e/fixtures/storybook';

const story = 'Components/Feedback/Dialog and toasts';

test('shows the named dialog only when open and calls the supplied close handler', async ({
	page,
}) => {
	await page.visit(story);
	const dialog = page.getByRole('dialog', { name: 'Details' });
	await expect(dialog).toBeHidden();
	await page.getByRole('button', { name: 'Open details' }).press('Enter');
	await expect(dialog).toBeVisible();
	await expect(dialog.getByText('More information.')).toBeVisible();
	const results = await new AxeBuilder({ page }).include('#storybook-root').analyze();
	expect(results.violations).toEqual([]);
	await dialog.getByRole('button', { name: 'Close details' }).press('Enter');
	await expect(dialog).toBeHidden();
});

test('renders the toast in a polite live list and supports caller-provided controls', async ({
	page,
}) => {
	await page.visit(story);
	await page.getByRole('button', { name: 'Show notification' }).click();
	const list = page.getByRole('list');
	await expect(list).toHaveAttribute('aria-live', 'polite');
	const toast = list.getByRole('listitem');
	await expect(toast.getByText('Project updated.')).toBeVisible();
	const results = await new AxeBuilder({ page }).include('#storybook-root').analyze();
	expect(results.violations).toEqual([]);
	await toast.getByRole('button', { name: 'Dismiss notification' }).click();
	await expect(toast).toBeHidden();
});
