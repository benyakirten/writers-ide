import { defineConfig } from '@playwright/test';

export default defineConfig({
	testDir: 'packages-js/components/tests',
	testMatch: '**/*.browser.test.ts',
	forbidOnly: Boolean(process.env.CI),
	reporter: [['list'], ['html', { outputFolder: 'browser-report', open: 'never' }]],
	projects: [
		{ name: 'chromium', use: { browserName: 'chromium' } },
		{ name: 'webkit', use: { browserName: 'webkit' } },
	],
	use: {
		baseURL: 'http://127.0.0.1:6007',
		trace: 'retain-on-failure',
		screenshot: 'only-on-failure',
	},
	webServer: {
		command:
			'pnpm build-storybook --disable-telemetry --output-dir storybook-static && pnpm exec vite preview --config .storybook/performance/vite.preview.config.ts --host 127.0.0.1 --port 6007 --strictPort',
		url: 'http://127.0.0.1:6007/index.json',
		stdout: 'pipe',
		timeout: 180000,
		reuseExistingServer: false,
	},
});
