import { defineConfig } from '@playwright/test';

export default defineConfig({
	testDir: 'e2e',
	testMatch: 'plugin-manifest-runtime.test.ts',
	forbidOnly: Boolean(process.env.CI),
	workers: 1,
	timeout: 60_000,
	globalTimeout: 300_000,
	reporter: 'list',
	outputDir: 'test-results/manifest-runtime',
	use: {
		baseURL: 'http://127.0.0.1:4182',
		trace: 'retain-on-failure',
		screenshot: 'only-on-failure',
	},
	projects: [
		{ name: 'chromium', use: { browserName: 'chromium' } },
		{ name: 'webkit', use: { browserName: 'webkit' } },
	],
	webServer: {
		command:
			'pnpm exec vite build --config e2e/fixtures/manifest-runtime/vite.config.ts && pnpm exec vite preview --config e2e/fixtures/manifest-runtime/vite.config.ts --host 127.0.0.1 --port 4182 --strictPort',
		url: 'http://127.0.0.1:4182',
		timeout: 240_000,
		reuseExistingServer: false,
	},
});
