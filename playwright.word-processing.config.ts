import { defineConfig } from '@playwright/test';

export default defineConfig({
	testDir: 'e2e',
	testMatch: [
		'word-processing.test.ts',
		'word-processing-behaviors.test.ts',
		'word-processing-renderers.test.ts',
		'word-processing-renderer-pagination.test.ts',
		'word-processing-discard-fence.test.ts',
		'word-processing-authored-content.test.ts',
		'word-processing-history-comparison.test.ts',
		'word-processing-git-history.test.ts',
		'word-processing-authored-preview.test.ts',
		'word-processing-layout-markers.test.ts',
		'word-processing-authored-project-history.test.ts',
		'word-processing-authored-save-source.test.ts',
		'word-processing-manuscript-boundary.test.ts',
		'word-processing-incremental-manuscript.test.ts',
	],
	forbidOnly: Boolean(process.env.CI),
	workers: process.env.CI ? 2 : undefined,
	reporter: 'list',
	outputDir: 'test-results/word-processing',
	use: {
		baseURL: 'http://127.0.0.1:4177',
		trace: 'retain-on-failure',
		screenshot: 'only-on-failure',
	},
	projects: [
		{ name: 'chromium', use: { browserName: 'chromium' } },
		{ name: 'webkit', use: { browserName: 'webkit' } },
	],
	webServer: {
		command:
			'pnpm build:locales && pnpm exec vite build --config e2e/fixtures/word-processing/vite.config.ts && pnpm exec vite preview --config e2e/fixtures/word-processing/vite.config.ts --host 127.0.0.1 --port 4177 --strictPort',
		url: 'http://127.0.0.1:4177',
		timeout: 120000,
		reuseExistingServer: false,
	},
});
