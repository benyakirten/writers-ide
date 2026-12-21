import { fileURLToPath } from 'node:url';
import { defineConfig } from '@playwright/test';

const root = fileURLToPath(new URL('../../../', import.meta.url));
const baseURL = 'http://127.0.0.1:4317';

export default defineConfig({
	testDir: '.',
	testMatch: [
		'save-reopen.browser.ts',
		'project-session.browser.ts',
		'input-observation.browser.ts',
		'incremental-session.browser.ts',
		'bulk-undo.browser.ts',
		'incremental-transfer-benchmark.browser.ts',
	],
	forbidOnly: Boolean(process.env.CI),
	use: { baseURL },
	projects: [
		{ name: 'chromium', use: { browserName: 'chromium' } },
		{ name: 'webkit', use: { browserName: 'webkit' } },
	],
	webServer: {
		cwd: root,
		command:
			'pnpm exec vite --config prototypes/save-reopen/frontend/vite.config.ts --host 127.0.0.1 --port 4317 --strictPort',
		url: baseURL,
		reuseExistingServer: false,
	},
});
