import { expect, type Locator } from '@playwright/test';
import { test } from './fixtures/smoke';
import { appShortcutModifier } from './fixtures/shortcut-modifier';
import { replaceDocument, selectTextRange } from './fixtures/pagination-selection';

const placementId =
	'component:' +
	JSON.stringify(['@writers-ide/basic-menu', 'toolbar', 'toolbar', 'basic-menu', null]);
const toolbar = `[data-dock-item-id='${placementId}']`;
const notice = 'Plugin choices apply only to this session. Reloading restores the defaults.';

function feature(manager: Locator, name: string) {
	return manager
		.getByRole('article')
		.filter({ has: manager.page().getByRole('heading', { name, exact: true }) });
}
async function confirm(manager: Locator, consent = false) {
	const review = manager.getByRole('group', { name: 'Review plugin change', exact: true });
	await expect(review).toBeVisible();
	if (consent) {
		await expect(
			review.getByRole('button', { name: 'Confirm change', exact: true }),
		).toBeDisabled();
		await review
			.getByRole('checkbox', {
				name: /^I consent to (stopping the listed dependent components|enabling the listed required providers)\.$/,
				exact: true,
			})
			.check();
	}
	await review.getByRole('button', { name: 'Confirm change', exact: true }).click();
	await expect(review).toHaveCount(0);
}

async function openWithKeyboard(launcher: Locator) {
	// Retry only focus setup. The Enter action and dialog assertions run once.
	await expect
		.poll(
			async () => {
				await launcher.focus();
				return launcher.evaluate(
					(button) =>
						button.ownerDocument.activeElement === button && button.ownerDocument.hasFocus(),
				);
			},
			{ message: 'Plugins launcher must own keyboard focus before Enter' },
		)
		.toBe(true);
	await launcher.press('Enter');
}

test('the Settings shortcut opens General and restores editor focus on close', async ({
	page,
	app,
}) => {
	const modifier = await appShortcutModifier(page);
	await app.editor.focus();
	await page.keyboard.press(`${modifier}+Comma`);
	const settings = page.getByRole('dialog', { name: 'Settings', exact: true });
	await expect(settings.getByRole('tab', { name: 'General', exact: true })).toBeFocused();
	await page.keyboard.press('ArrowRight');
	await expect(settings.getByRole('tab', { name: 'Plugins', exact: true })).toHaveAttribute(
		'aria-selected',
		'true',
	);
	await page.keyboard.press('Escape');
	await expect(settings).not.toBeVisible();
	await expect(app.editor).toBeFocused();
});

test('keyboard launch establishes focus after another callback displaces it', async ({
	page,
	app,
}) => {
	await app.editor.focus();
	const launcher = page.getByRole('button', { name: 'Settings', exact: true });
	await launcher.evaluate((button) => {
		button.addEventListener('focus', () => queueMicrotask(() => button.blur()), { once: true });
	});
	await openWithKeyboard(launcher);
	const manager = page.getByRole('dialog', { name: 'Settings', exact: true });
	await expect(manager).toBeVisible();
	await page.keyboard.press('Escape');
	await expect(manager).not.toBeVisible();
	await expect(launcher).toBeFocused();
});

test('opens with the keyboard, discards an unconfirmed review on close, and restores focus', async ({
	page,
	app,
}) => {
	await expect(app.editor).toBeVisible();
	const launcher = page.getByRole('button', { name: 'Settings', exact: true });
	await openWithKeyboard(launcher);
	const manager = page.getByRole('dialog', { name: 'Settings', exact: true });
	await expect(manager).toBeVisible();
	await manager.getByRole('tab', { name: 'Plugins', exact: true }).click();
	for (const text of [
		notice,
		'@writers-ide/basic-menu',
		'@writers-ide/word-processing',
		'0.1.0',
		'trusted bundled plugins',
		'not sandboxed',
		'contributions.toolbar',
	]) {
		await expect(manager).toContainText(text);
	}
	await expect(manager.getByRole('status')).toHaveText(['Active', 'Active', 'Active', 'Active']);
	await expect(manager.getByRole('button', { name: /install/i })).toHaveCount(0);
	await manager.getByRole('button', { name: 'Disable Basic Menu', exact: true }).click();
	const review = manager.getByRole('group', { name: 'Review plugin change', exact: true });
	await expect(review.getByRole('button', { name: 'Cancel', exact: true })).toBeFocused();
	await review.getByRole('button', { name: 'Cancel', exact: true }).click();
	await expect(
		manager.getByRole('button', { name: 'Disable Basic Menu', exact: true }),
	).toBeFocused();
	await manager.getByRole('button', { name: 'Disable Basic Menu', exact: true }).click();
	await page.keyboard.press('Escape');
	await expect(manager).not.toBeVisible();
	await expect(launcher).toBeFocused();
	await launcher.click();
	await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
	await expect(review).toHaveCount(0);
	await expect(feature(manager, 'Basic Menu').getByRole('status')).toHaveText('Active');
	await manager.getByRole('button', { name: 'Close Settings', exact: true }).click();
	await expect(launcher).toBeFocused();
});

test('reviews formatting toggles and preserves the editor, content, selection, formatting and undo', async ({
	page,
	app,
}) => {
	const source = page.locator(toolbar);
	await expect(source).toHaveCount(1);
	const originalBar = await source.getAttribute('data-dock-bar-id');
	const editorNode = await app.editor.elementHandle();
	const prefix = 'Before ';
	await replaceDocument(app.editor, prefix);
	const text = 'Session formatting preservation ';
	await page.keyboard.insertText(text);
	await selectTextRange(app.editor, prefix.length + text.length, prefix.length);
	await source.getByRole('button', { name: 'Add Bold to text.', exact: true }).click();
	const marked = app.editor.locator('strong').filter({ hasText: text });
	await expect(marked).toHaveCount(1);
	const originalText = await app.editor.textContent();
	const selection = await page.evaluate(() => window.getSelection()?.toString());

	const manager = page.getByRole('dialog', { name: 'Settings', exact: true });
	const launcher = page.getByRole('button', { name: 'Settings', exact: true });
	for (let cycle = 0; cycle < 2; cycle++) {
		await launcher.click();
		await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
		await manager.getByRole('button', { name: 'Disable Basic Menu', exact: true }).click();
		await expect(feature(manager, 'Basic Menu').getByRole('status')).toHaveText('Active');
		await confirm(manager);
		await expect(feature(manager, 'Basic Menu')).toContainText('Disabled');
		await expect(feature(manager, 'Basic Menu').getByRole('status')).toHaveText('Inactive');
		await expect(manager).toContainText('Choice result: Updated for this session');
		await expect(manager).toContainText('Runtime: stopped');
		await expect(source.locator('button[aria-label*="Bold"]')).toHaveCount(0);
		await expect(source).toHaveAttribute('data-dock-bar-id', originalBar!);
		await manager.getByRole('button', { name: 'Close Settings', exact: true }).click();
		await expect.poll(() => app.editor.textContent()).toBe(originalText);
		await expect(marked).toHaveCount(1);

		await launcher.click();
		await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
		await expect(manager).toContainText('Choice result: Updated for this session');
		await manager.getByRole('button', { name: 'Enable Basic Menu', exact: true }).click();
		await confirm(manager);
		await expect(feature(manager, 'Basic Menu').getByRole('status')).toHaveText('Active');
		await manager.getByRole('button', { name: 'Close Settings', exact: true }).click();
		await expect(source).toHaveAttribute('data-dock-bar-id', originalBar!);
	}
	expect(await editorNode!.evaluate((node) => node.isConnected)).toBe(true);
	expect(await app.editor.evaluate((node, original) => node === original, editorNode)).toBe(true);
	await expect(manager).not.toBeVisible();
	await expect(launcher).toBeFocused();
	// Finish native dialog focus/selection delivery before refocusing the contenteditable.
	await page.evaluate(
		() =>
			new Promise<void>((resolve) => {
				requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
			}),
	);
	await app.editor.focus();
	await expect.poll(() => page.evaluate(() => window.getSelection()?.toString())).toBe(selection);
	// Undo is currently configured as Meta+z on every platform, not ControlOrMeta+z.
	await page.keyboard.press('Meta+z');
	await expect(marked).toHaveCount(0);
	await expect.poll(() => app.editor.textContent()).toBe(originalText);
	await source.getByRole('button', { name: 'Add Bold to text.', exact: true }).click();
	await expect(marked).toHaveCount(1);
});

for (const name of ['Basic Menu', 'Editor integration']) {
	test(`${name}: disabling removes formatting keys but preserves typing, deletion and keyboard history`, async ({
		page,
		app,
	}) => {
		const editorNode = await app.editor.elementHandle();
		const text = 'Keyboard lifetime regression ';
		await replaceDocument(app.editor, text);
		await selectTextRange(app.editor, text.length, 0);
		// Use the actual application's configured defaults, not a new platform map.
		await page.keyboard.press('Meta+b');
		const marked = app.editor.locator('strong').filter({ hasText: text });
		await expect(marked).toHaveCount(1);
		const originalText = await app.editor.textContent();
		const launcher = page.getByRole('button', { name: 'Settings', exact: true });
		const manager = page.getByRole('dialog', { name: 'Settings', exact: true });
		await launcher.click();
		await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
		await manager.getByRole('button', { name: `Disable ${name}`, exact: true }).click();
		await confirm(manager, name === 'Editor integration');
		await manager.getByRole('button', { name: 'Close Settings', exact: true }).click();
		await page.evaluate(
			() =>
				new Promise<void>((resolve) =>
					requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
				),
		);
		await app.editor.focus();
		await selectTextRange(app.editor, text.length, 0);
		await page.keyboard.press('Meta+b');
		await expect(marked).toHaveCount(1);
		await page.keyboard.press('Meta+z');
		await expect(marked).toHaveCount(0);
		await page.keyboard.press('Meta+y');
		await expect(marked).toHaveCount(1);
		await page.keyboard.press('ArrowRight');
		await page.keyboard.insertText('!');
		await expect(app.editor).toContainText(text + '!');
		await page.keyboard.press('Backspace');
		await expect.poll(() => app.editor.textContent()).toBe(originalText);
		await selectTextRange(app.editor, text.length, 0);
		for (let cycle = 0; cycle < 2; cycle++) {
			await launcher.click();
			await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
			await manager.getByRole('button', { name: `Enable ${name}`, exact: true }).click();
			await confirm(manager);
			await expect(manager.getByRole('status')).toHaveText([
				'Active',
				'Active',
				'Active',
				'Active',
			]);
			await manager.getByRole('button', { name: 'Close Settings', exact: true }).click();
			await page.evaluate(
				() =>
					new Promise<void>((resolve) =>
						requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
					),
			);
			await app.editor.focus();
			await selectTextRange(app.editor, text.length, 0);
			await page.keyboard.press('Meta+b');
			await expect(marked).toHaveCount(0);
			await page.keyboard.press('Meta+b');
			await expect(marked).toHaveCount(1);
			if (cycle === 0) {
				await launcher.click();
				await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
				await manager.getByRole('button', { name: `Disable ${name}`, exact: true }).click();
				await confirm(manager, name === 'Editor integration');
				await manager.getByRole('button', { name: 'Close Settings', exact: true }).click();
			}
		}
		expect(await app.editor.evaluate((node, original) => node === original, editorNode)).toBe(true);
	});
}

test('reviews provider cascade, preserves menu intent, and discloses dependency choice changes', async ({
	page,
	app,
}) => {
	const originalText = await app.editor.textContent();
	const editorNode = await app.editor.elementHandle();
	const manager = page.getByRole('dialog', { name: 'Settings', exact: true });
	const launcher = page.getByRole('button', { name: 'Settings', exact: true });
	await launcher.click();
	await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
	await manager.getByRole('button', { name: 'Disable Editor integration', exact: true }).click();
	const review = manager.getByRole('group', { name: 'Review plugin change', exact: true });
	await expect(review.getByRole('list').nth(1).getByRole('listitem')).toHaveText([
		'Basic Menu',
		'Editor integration',
	]);
	await confirm(manager, true);
	await expect(feature(manager, 'Editor integration')).toContainText('Disabled');
	await expect(feature(manager, 'Basic Menu')).toContainText('Enabled');
	await expect(feature(manager, 'Basic Menu').getByRole('status')).toHaveText('Blocked');
	await expect(feature(manager, 'Basic Menu')).toContainText(
		'Required provider unavailable: Editor integration',
	);
	await manager.getByRole('button', { name: 'Enable Editor integration', exact: true }).click();
	await confirm(manager);
	await expect(manager.getByRole('status')).toHaveText(['Active', 'Active', 'Active', 'Active']);
	// Explicitly disable the menu too, so enabling it must propose both choices.
	await manager.getByRole('button', { name: 'Disable Basic Menu', exact: true }).click();
	await confirm(manager);
	await manager.getByRole('button', { name: 'Disable Editor integration', exact: true }).click();
	if (await review.getByRole('checkbox').count()) {
		await confirm(manager, true);
	} else {
		await confirm(manager);
	}
	await manager.getByRole('button', { name: 'Enable Basic Menu', exact: true }).click();
	await expect(review).toContainText('Basic Menu: disabled → enabled');
	await expect(review).toContainText('Editor integration: disabled → enabled (required provider)');
	await confirm(manager, true);
	await expect(manager.getByRole('status')).toHaveText(['Active', 'Active', 'Active', 'Active']);
	await manager.getByRole('button', { name: 'Close Settings', exact: true }).click();
	expect(await editorNode!.evaluate((node) => node.isConnected)).toBe(true);
	await expect.poll(() => app.editor.textContent()).toBe(originalText);
});

test('session auto-confirm skips routine reviews but retains dependency consent and resets on reload', async ({
	page,
	app,
}) => {
	await expect(app.editor).toBeVisible();
	const launcher = page.getByRole('button', { name: 'Settings', exact: true });
	const manager = page.getByRole('dialog', { name: 'Settings', exact: true });
	const preference = manager.getByRole('checkbox', {
		name: 'Apply routine changes without confirmation',
		exact: true,
	});
	const review = manager.getByRole('group', { name: 'Review plugin change', exact: true });
	await launcher.click();
	await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
	await expect(preference).not.toBeChecked();
	await preference.check();
	await manager.getByRole('button', { name: 'Disable Basic Menu', exact: true }).click();
	await expect(feature(manager, 'Basic Menu').getByRole('status')).toHaveText('Inactive');
	await expect(review).toHaveCount(0);
	await expect(manager).toContainText('Choice result: Updated for this session');
	await manager.getByRole('button', { name: 'Enable Basic Menu', exact: true }).click();
	await expect(feature(manager, 'Basic Menu').getByRole('status')).toHaveText('Active');
	await expect(review).toHaveCount(0);
	await manager.getByRole('button', { name: 'Close Settings', exact: true }).click();
	await launcher.click();
	await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
	await expect(preference).toBeChecked();

	await manager.getByRole('button', { name: 'Disable Editor integration', exact: true }).click();
	await expect(feature(manager, 'Editor integration').getByRole('status')).toHaveText('Active');
	await expect(preference).toBeDisabled();
	await confirm(manager, true);
	await expect(feature(manager, 'Basic Menu').getByRole('status')).toHaveText('Blocked');
	await manager.getByRole('button', { name: 'Disable Basic Menu', exact: true }).click();
	await expect(feature(manager, 'Basic Menu')).toContainText('Disabled');
	await expect(review).toHaveCount(0);
	await manager.getByRole('button', { name: 'Enable Basic Menu', exact: true }).click();
	await expect(review).toContainText('Editor integration: disabled → enabled (required provider)');
	await confirm(manager, true);
	await expect(manager.getByRole('status')).toHaveText(['Active', 'Active', 'Active', 'Active']);

	await preference.uncheck();
	await manager.getByRole('button', { name: 'Disable Basic Menu', exact: true }).click();
	await expect(review).toBeVisible();
	await review.getByRole('button', { name: 'Cancel', exact: true }).click();
	await preference.check();
	await page.reload();
	await expect(app.editor).toBeVisible();
	await launcher.click();
	await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
	await expect(preference).not.toBeChecked();
	await manager.getByRole('button', { name: 'Disable Basic Menu', exact: true }).click();
	await expect(review).toBeVisible();
});

test('reload restores the default Enabled choices rather than persisting session choices', async ({
	page,
	app,
}) => {
	await expect(app.editor).toBeVisible();
	const launcher = page.getByRole('button', { name: 'Settings', exact: true });
	const manager = page.getByRole('dialog', { name: 'Settings', exact: true });
	await launcher.click();
	await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
	await manager.getByRole('button', { name: 'Disable Basic Menu', exact: true }).click();
	await confirm(manager);
	await expect(feature(manager, 'Basic Menu')).toContainText('Disabled');
	await page.reload();
	await expect(app.editor).toBeVisible();
	await launcher.click();
	await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
	await expect(manager).toContainText(notice);
	await expect(manager.getByRole('status')).toHaveText(['Active', 'Active', 'Active', 'Active']);
	for (const name of ['Editor integration', 'Basic Menu']) {
		await expect(feature(manager, name)).toContainText('Enabled');
	}
	await expect(manager).not.toContainText('Latest action result');
});

test('retains the qualified toolbar placement through vertical docking, floating and reviewed toggles', async ({
	page,
	app,
}) => {
	await expect(app.editor).toBeVisible();
	const source = page.locator(toolbar);
	await expect(source).toHaveAttribute('data-dock-item-id', placementId);
	const launcher = page.getByRole('button', { name: 'Settings', exact: true });
	const manager = page.getByRole('dialog', { name: 'Settings', exact: true });
	const rightDock = page.locator('[data-dock="INLINE_END"]');

	async function dragBar(target: Locator) {
		const handle = page.getByRole('button', { name: 'Drag toolbar', exact: true });
		await expect(handle).toBeVisible();
		const start = await handle.boundingBox();
		expect(start).not.toBeNull();
		const x = start!.x + start!.width / 2;
		const y = start!.y + start!.height / 2;
		await page.mouse.move(x, y);
		await page.mouse.down();
		await page.mouse.move(x + 8, y + 8, { steps: 4 });
		await expect(page.locator('[data-dock-dragging="true"]')).toHaveCount(1);
		await expect(target).toBeVisible();
		const end = await target.boundingBox();
		expect(end).not.toBeNull();
		await page.mouse.move(end!.x + end!.width / 2, end!.y + end!.height / 2, { steps: 20 });
		await page.mouse.up();
		await expect(page.locator('[data-dock-dragging="true"]')).toHaveCount(0);
		// The pointer sensor retains its document click suppressor for 50 ms after release.
		// Wait for that cleanup before activating a control, including via the keyboard.
		await page.waitForTimeout(60);
	}
	async function toggleAtCurrentPlacement() {
		const bar = await source.getAttribute('data-dock-bar-id');
		await launcher.focus();
		await page.keyboard.press('Enter');
		await expect(manager).toBeVisible();
		await manager.getByRole('tab', { name: 'Plugins', exact: true }).click();
		await manager.getByRole('button', { name: 'Disable Basic Menu', exact: true }).click();
		await confirm(manager);
		await expect(source).toHaveAttribute('data-dock-item-id', placementId);
		await expect(source).toHaveAttribute('data-dock-bar-id', bar!);
		await expect(source.locator('button[aria-label*="Bold"]')).toHaveCount(0);
		await manager.getByRole('button', { name: 'Enable Basic Menu', exact: true }).click();
		await confirm(manager);
		await manager.getByRole('button', { name: 'Close Settings', exact: true }).click();
		await expect(
			source.getByRole('button', { name: 'Add Bold to text.', exact: true }),
		).toBeVisible();
		await expect(source).toHaveAttribute('data-dock-item-id', placementId);
		await expect(source).toHaveAttribute('data-dock-bar-id', bar!);
		await expect(page.locator(toolbar)).toHaveCount(1);
	}
	await dragBar(rightDock.locator('.dock-gap'));
	await expect(rightDock.locator(toolbar)).toHaveCount(1);
	await toggleAtCurrentPlacement();
	await expect(rightDock.locator(toolbar)).toHaveCount(1);
	await dragBar(page.locator('main.main'));
	await expect(page.locator('.floater').locator(toolbar)).toHaveCount(1);
	await toggleAtCurrentPlacement();
	await expect(page.locator('.floater').locator(toolbar)).toHaveCount(1);
});
