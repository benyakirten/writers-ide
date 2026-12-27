import { defineConfig } from '@playwright/test';

const port = 4186;
const baseURL = `http://127.0.0.1:${port}`;
const config = 'e2e/fixtures/word-processing/vite.config.ts';

export default defineConfig({
	testDir: 'performance',
	testMatch: 'manuscript-window.test.ts',
	workers: 1,
	retries: 0,
	timeout: 120_000,
	reporter: [['list'], ['html', { outputFolder: 'manuscript-window-report', open: 'never' }]],
	outputDir: 'manuscript-window-results',
	use: {
		baseURL,
		browserName: 'chromium',
		viewport: { width: 1280, height: 900 },
		deviceScaleFactor: 1,
		trace: 'retain-on-failure',
	},
	webServer: {
		command: `pnpm build:locales && pnpm exec vite build --config ${config} && pnpm exec vite preview --config ${config} --host 127.0.0.1 --port ${port} --strictPort`,
		url: baseURL,
		timeout: 120_000,
		reuseExistingServer: false,
	},
});
