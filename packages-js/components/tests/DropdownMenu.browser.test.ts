import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '../../../e2e/fixtures/storybook';

const story = 'Components/Dropdown menu/Bar settings';

test('navigates radio and disabled items without activating the external highlight', async ({
	page,
}) => {
	await page.visit(story);
	const trigger = page.getByRole('button', { name: 'Bar settings' });
	await trigger.press('ArrowDown');
	const top = page.getByRole('menuitemradio', { name: 'Top' });
	const bottom = page.getByRole('menuitemradio', { name: 'Bottom' });
	await expect(top).toBeFocused();
	await expect(top).toHaveCSS('background-color', 'rgb(30, 64, 175)');
	await expect(top).toHaveCSS('color', 'rgb(255, 255, 255)');
	await expect(bottom).toHaveClass(/highlighted/);
	await expect(bottom).toHaveAttribute('aria-checked', 'false');
	const results = await new AxeBuilder({ page }).include('#storybook-root').analyze();
	expect(results.violations).toEqual([]);

	await page.keyboard.press('End');
	const locked = page.getByRole('menuitem', { name: 'Locked' });
	await expect(locked).toBeFocused();
	await page.keyboard.press('Enter');
	await expect(locked).toBeFocused();
	await expect(page.getByText('Move count: 0')).toBeVisible();

	await page.keyboard.press('b');
	await expect(bottom).toBeFocused();
	await page.keyboard.press('Enter');
	await expect(trigger).toBeFocused();
	await expect(page.getByText('Current position: bottom')).toBeVisible();
	await expect(page.getByRole('menu')).toBeHidden();
});

test('shares one active highlight between pointer and keyboard navigation', async ({ page }) => {
	await page.visit(story);
	const trigger = page.getByRole('button', { name: 'Bar settings' });
	await trigger.click();
	const menu = page.getByRole('menu');
	const top = menu.getByRole('menuitemradio', { name: 'Top' });
	const move = menu.getByRole('menuitem', { name: 'Move' });
	const locked = menu.getByRole('menuitem', { name: 'Locked' });
	await expect(top).toBeFocused();
	await move.hover();
	await expect(move).toBeFocused();
	await expect(move).toHaveCSS('background-color', 'rgb(30, 64, 175)');
	await expect(top).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
	await page.keyboard.press('ArrowDown');
	await expect(locked).toBeFocused();
	await expect(locked).toHaveCSS('background-color', 'rgb(30, 64, 175)');
	await expect(move).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
	await page.keyboard.press('Enter');
	await expect(menu).toBeVisible();
	await expect(page.getByText('Move count: 0')).toBeVisible();
	await page.keyboard.press('Escape');
	await expect(trigger).toBeFocused();
});

test('flips above a transformed anchor and dismisses on Escape or outside click', async ({
	page,
}) => {
	await page.visit(story, { atBottom: true });
	const trigger = page.getByRole('button', { name: 'Bar settings' });
	const menu = page.getByRole('menu');
	const outside = page.getByRole('textbox', { name: 'Next control' });
	await trigger.click();
	await expect(menu).toBeVisible();
	const menuRect = await menu.boundingBox();
	const triggerRect = await trigger.boundingBox();
	expect(menuRect!.y + menuRect!.height).toBeLessThan(triggerRect!.y);
	expect(menuRect!.x + menuRect!.width).toBeLessThanOrEqual(page.viewportSize()!.width);
	await page.keyboard.press('Escape');
	await expect(menu).toBeHidden();
	await expect(trigger).toBeFocused();
	await trigger.click();
	await outside.click();
	await expect(menu).toBeHidden();
	await trigger.press('ArrowDown');
	await page.keyboard.press('Tab');
	await expect(menu).toBeHidden();
	await expect(outside).toBeFocused();
});
