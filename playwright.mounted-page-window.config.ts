import { defineConfig } from '@playwright/test';

const config = 'e2e/fixtures/word-processing/vite.config.ts';
export const mountedPageWindowTestMatch = 'mounted-page-window.test.ts';
export const mountedPageWindowServer = {
	command: `pnpm build:locales && pnpm exec vite --config ${config} --host 127.0.0.1 --port 4187 --strictPort`,
	url: 'http://127.0.0.1:4187',
	timeout: 120_000,
};

export default defineConfig({
	testDir: 'performance',
	testMatch: mountedPageWindowTestMatch,
	workers: 1,
	outputDir: 'test-results/mounted-page-window',
	projects: [
		{ name: 'chromium', use: { browserName: 'chromium' } },
		{ name: 'webkit', use: { browserName: 'webkit' } },
	],
	use: {
		baseURL: mountedPageWindowServer.url,
		viewport: { width: 1280, height: 900 },
		trace: 'retain-on-failure',
	},
	webServer: mountedPageWindowServer,
});
