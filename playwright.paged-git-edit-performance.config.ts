import { defineConfig } from '@playwright/test';
import appConfig from './playwright.config';

const baseURL = 'http://127.0.0.1:4188';
const outputDir = 'test-results/paged-git-edit';

export default defineConfig({
	...appConfig,
	testDir: 'performance',
	testMatch: 'paged-git-edit.test.ts',
	workers: 1,
	retries: 0,
	timeout: 150_000,
	reporter: [['list'], ['json', { outputFile: `${outputDir}/report.json` }]],
	outputDir,
	use: { ...appConfig.use, baseURL },
	webServer: {
		command: 'pnpm build:locales && pnpm dev --host 127.0.0.1 --port 4188 --strictPort',
		url: baseURL,
		timeout: 120_000,
		reuseExistingServer: false,
	},
});
