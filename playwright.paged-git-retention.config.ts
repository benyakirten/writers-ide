import { defineConfig } from '@playwright/test';
import editConfig from './playwright.paged-git-edit-performance.config';

const outputDir = 'test-results/paged-git-retention';

export default defineConfig({
	...editConfig,
	testMatch: 'paged-git-retention.test.ts',
	projects: [{ name: 'chromium', use: { browserName: 'chromium' } }],
	reporter: [['list'], ['json', { outputFile: `${outputDir}/report.json` }]],
	outputDir,
});
