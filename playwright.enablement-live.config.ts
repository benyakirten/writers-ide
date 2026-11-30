import { defineConfig } from '@playwright/test';

export default defineConfig({
	testDir: 'e2e',
	testMatch: 'plugin-enablement-live.test.ts',
	forbidOnly: Boolean(process.env.CI),
	workers: 1,
	timeout: 45_000,
	globalTimeout: 240_000,
	reporter: 'list',
	outputDir: 'test-results/enablement-live',
	use: {
		baseURL: 'http://127.0.0.1:4184',
		trace: 'retain-on-failure',
		screenshot: 'only-on-failure',
	},
	projects: [
		{ name: 'chromium', use: { browserName: 'chromium' } },
		{ name: 'webkit', use: { browserName: 'webkit' } },
	],
	webServer: {
		command:
			'pnpm exec vite build --config e2e/fixtures/enablement-live/vite.config.ts && pnpm exec vite preview --config e2e/fixtures/enablement-live/vite.config.ts --host 127.0.0.1 --port 4184 --strictPort',
		url: 'http://127.0.0.1:4184',
		timeout: 120_000,
		reuseExistingServer: false,
	},
});
