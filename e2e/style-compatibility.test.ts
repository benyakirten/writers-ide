import { expect, test } from '@playwright/test';

test('applies light and dark theme variables to the real plugin manager', async ({ page }) => {
	await page.goto('/');
	await page.getByRole('button', { name: 'Settings', exact: true }).click();
	const dialog = page.getByRole('dialog', { name: 'Settings' });
	await dialog.getByRole('tab', { name: 'Plugins', exact: true }).click();
	await expect(dialog).toHaveCSS('background-color', 'rgb(255, 255, 255)');
	await expect(dialog).toHaveCSS('color', 'rgb(2, 8, 23)');
	await expect(dialog).toHaveCSS('border-color', 'rgb(226, 232, 240)');
	await expect(dialog).toHaveCSS('border-radius', '8px');

	await page.locator('html').evaluate((element) => element.classList.add('dark'));
	await expect(dialog).toHaveCSS('background-color', 'rgb(2, 8, 23)');
	await expect(dialog).toHaveCSS('color', 'rgb(248, 250, 252)');
	await expect(dialog).toHaveCSS('border-color', 'rgb(30, 41, 59)');

	const bounds = await dialog.boundingBox();
	expect(bounds).not.toBeNull();
	const viewport = page.viewportSize()!;
	expect(Math.abs(bounds!.x + bounds!.width / 2 - viewport.width / 2)).toBeLessThan(1);
});

test('keeps Settings the same size across tabs and scrolls only the panel', async ({ page }) => {
	await page.setViewportSize({ width: 1000, height: 600 });
	await page.goto('/');
	await page.getByRole('button', { name: 'Settings', exact: true }).click();
	const dialog = page.getByRole('dialog', { name: 'Settings' });
	await expect(dialog).toHaveCSS('width', '700px');
	await expect(dialog).toHaveCSS('height', '468px');
	const tabs = dialog.getByRole('tablist');
	await tabs.getByRole('tab', { name: 'Plugins', exact: true }).click();
	await expect(dialog).toHaveCSS('width', '700px');
	await expect(dialog).toHaveCSS('height', '468px');

	const panel = dialog.getByRole('tabpanel', { name: 'Plugins', exact: true });
	const close = dialog.getByRole('button', { name: 'Close Settings', exact: true });
	const before = await close.boundingBox();
	await expect
		.poll(() => panel.evaluate((node) => node.scrollHeight > node.clientHeight))
		.toBe(true);
	await panel.hover();
	await page.mouse.wheel(0, 450);
	await expect.poll(() => panel.evaluate((node) => node.scrollTop)).toBeGreaterThan(0);
	await expect(tabs).toBeInViewport();
	await expect(close).toBeInViewport();
	expect(await close.boundingBox()).toEqual(before);
	expect(await dialog.evaluate((node) => node.scrollTop)).toBe(0);
});

test('keeps the demo layout centered with a 1400px maximum and 2rem padding', async ({ page }) => {
	await page.goto('/demo');
	const container = page.getByRole('main');
	await page.setViewportSize({ width: 1280, height: 800 });
	await expect(container).toHaveCSS('width', '1280px');
	await expect(container).toHaveCSS('padding-left', '32px');
	await expect(container).toHaveCSS('padding-right', '32px');

	await page.setViewportSize({ width: 1600, height: 800 });
	await expect(container).toHaveCSS('width', '1400px');
	await expect(container).toHaveCSS('margin-left', '100px');
	await expect(container).toHaveCSS('margin-right', '100px');
});

test('keeps placeholder color and an enabled button cursor', async ({ page }) => {
	await page.goto('/demo');
	const greet = page.getByRole('button', { name: 'Greet' });
	await expect(greet).toHaveCSS('cursor', 'pointer');
	await greet.evaluate((button: HTMLButtonElement) => {
		button.disabled = true;
	});
	await expect(greet).toHaveCSS('cursor', /^(auto|default)$/);
	const placeholderColor = await page
		.getByPlaceholder('Enter a name...')
		.evaluate((element) => getComputedStyle(element, '::placeholder').color);
	expect(placeholderColor).toBe('rgb(156, 163, 175)');
});

test('keeps a focus outline on a real control in forced-colors mode', async ({ page }) => {
	await page.goto('/');
	const trigger = page.getByRole('button', { name: 'Position item', exact: true }).first();
	await page.keyboard.press('Tab');
	await trigger.focus();
	await expect(trigger).toHaveCSS('outline-style', 'solid');
	await expect(trigger).toHaveCSS('outline-width', '2px');
	await page.emulateMedia({ forcedColors: 'active' });
	await expect(trigger).toHaveCSS('outline-style', 'solid');
	await expect(trigger).toHaveCSS('outline-width', '2px');
});
