import { defineConfig } from '@playwright/test';

export default defineConfig({
	testDir: 'e2e',
	// Library/host fixtures run on their own servers/configurations.
	testIgnore: [
		'tasks.test.ts',
		'plugin-dependencies.test.ts',
		'plugin-presentations.test.ts',
		'plugin-application-host.test.ts',
		'plugin-enablement-live.test.ts',
		'plugin-runtime-profile.test.ts',
		'plugin-manifest-runtime.test.ts',
		'**/fixtures/runtime-profile/*.test.mjs',
		'word-processing.test.ts',
		'word-processing-behaviors.test.ts',
		'word-processing-renderers.test.ts',
		'word-processing-renderer-pagination.test.ts',
		'word-processing-discard-fence.test.ts',
		'word-processing-authored-content.test.ts',
		'word-processing-authored-preview.test.ts',
		'word-processing-layout-markers.test.ts',
		'word-processing-authored-project-history.test.ts',
		'word-processing-authored-save-source.test.ts',
		'word-processing-manuscript-boundary.test.ts',
		'word-processing-incremental-manuscript.test.ts',
	],
	forbidOnly: Boolean(process.env.CI),
	workers: process.env.CI ? 2 : undefined,
	reporter: [['list'], ['html', { outputFolder: 'browser-report', open: 'never' }]],
	use: {
		baseURL: 'http://127.0.0.1:4173',
		viewport: { width: 1280, height: 900 },
		trace: 'retain-on-failure',
		screenshot: 'only-on-failure',
	},
	projects: [
		{ name: 'chromium', use: { browserName: 'chromium' } },
		{ name: 'webkit', use: { browserName: 'webkit' } },
	],
	webServer: {
		command: 'pnpm build && pnpm preview --host 127.0.0.1 --port 4173 --strictPort',
		url: 'http://127.0.0.1:4173',
		timeout: 120000,
		reuseExistingServer: false,
	},
});
