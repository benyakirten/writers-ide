import type { Page } from '@playwright/test';

export function appShortcutModifier(page: Page): Promise<'Meta' | 'Control'> {
	// The app uses the browser's user agent. ControlOrMeta uses the runner OS,
	// which differs when Playwright WebKit reports a Macintosh UA on Linux.
	return page.evaluate(() =>
		navigator.userAgent.toLowerCase().includes('mac') ? 'Meta' : 'Control',
	);
}
