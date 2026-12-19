import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '../../../e2e/fixtures/storybook';

const story = 'Components/Tooltip composition/Shared provider';

test('shows a shared tooltip on focus and dismisses it on Escape', async ({ page }) => {
	await page.visit(story);
	const bold = page.getByRole('button', { name: 'Bold' });
	await bold.focus();
	await expect(bold).toBeFocused();
	const tooltip = page.getByRole('tooltip');
	await expect(tooltip).toHaveText('Bold');
	await expect(bold).toHaveAccessibleDescription('Bold');

	// Axe checks the rendered colors, which are still blending during the fade-in.
	await expect(tooltip).toHaveCSS('opacity', '1');
	const results = await new AxeBuilder({ page }).include('#storybook-root').analyze();
	expect(results.violations).toEqual([]);

	await page.keyboard.press('Escape');
	await expect(tooltip).toBeHidden();
	await expect(bold).toBeFocused();
});

test('passes story arguments for a disabled trigger and custom tooltip content', async ({
	page,
}) => {
	await page.visit(story, { disabled: true });
	const bold = page.getByRole('button', { name: 'Bold' });
	await expect(bold).toBeDisabled();

	const indent = page.getByRole('button', { name: 'Indent' });
	await indent.focus();
	await expect(page.getByRole('tooltip')).toHaveText('Indent content');
});
