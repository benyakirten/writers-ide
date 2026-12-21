import { expect, test } from '@playwright/test';

test('input observation records browser events and accepted edits without using the project bridge', async ({
	page,
}) => {
	await page.addInitScript(() => {
		window.__WIDE_INPUT_OBSERVATION__ = true;
		window.__TAURI__ = {
			core: {
				invoke() {
					throw new Error('The observation fixture must not call the native bridge');
				},
			},
		};
	});
	await page.goto('/');
	const editor = page.locator('.ProseMirror');
	await expect(editor).toHaveText('Sample text:');
	await editor.click();
	await page.keyboard.type('harbor');
	await expect(editor).toContainText('harbor');
	await page.evaluate(() => window.dispatchEvent(new Event('wide-fixture-close-request')));
	const showTrace = page.getByRole('button', { name: 'Show trace' });
	await showTrace.click();
	await expect(editor).toBeFocused();
	await page.getByRole('textbox', { name: 'Move focus here' }).click();
	await showTrace.click();
	const output = page.getByTestId('input-observation-report');
	const report = JSON.parse((await output.textContent()) || 'null');
	expect(report.currentModel).toContain('harbor');
	const trace: { sequence: number; kind: string; model: string; trusted?: boolean }[] =
		report.trace;
	const accepted = trace.findLast((entry) => entry.kind === 'model-edit');
	const close = trace.find((entry) => entry.kind === 'native-close-delivered');
	const focusPress = trace.find((entry) => entry.kind === 'focus-target-pressed');
	const blur = trace.find((entry) => entry.kind === 'blur');
	expect(trace).toContainEqual(expect.objectContaining({ kind: 'beforeinput', trusted: true }));
	expect(accepted?.model).toContain('harbor');
	expect(close?.sequence).toBeGreaterThan(accepted?.sequence ?? Infinity);
	expect(focusPress?.sequence).toBeGreaterThan(close?.sequence ?? Infinity);
	expect(blur?.sequence).toBeGreaterThan(focusPress?.sequence ?? Infinity);
	await page.getByRole('button', { name: 'Reset sample' }).click();
	await expect(editor).toHaveText('Sample text:');
	await expect(output).toBeEmpty();
});
