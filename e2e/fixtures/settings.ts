import type { Page } from '@playwright/test';

export function workspaceSettings(page: Page) {
	return page.getByRole('dialog', { name: 'Settings', exact: true });
}

export async function openWorkspaceSettings(page: Page, tab: 'General' | 'Plugins' = 'General') {
	const dialog = workspaceSettings(page);
	await page.getByRole('button', { name: 'Settings', exact: true }).click();
	await dialog.getByRole('tab', { name: tab, exact: true }).click();
	return dialog;
}

export function closeWorkspaceSettings(page: Page) {
	return workspaceSettings(page)
		.getByRole('button', { name: 'Close Settings', exact: true })
		.click();
}
