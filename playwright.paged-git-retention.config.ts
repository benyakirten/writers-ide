import { defineConfig } from '@playwright/test';
import editConfig from './playwright.paged-git-edit-performance.config';

const outputDir = 'test-results/paged-git-retention';
const browserName = process.env.PAGED_GIT_RETENTION_BROWSER === 'webkit' ? 'webkit' : 'chromium';

export default defineConfig({
	...editConfig,
	testMatch: 'paged-git-retention.test.ts',
	projects: [{ name: browserName, use: { browserName } }],
	reporter: [['list'], ['json', { outputFile: `${outputDir}/report.json` }]],
	outputDir,
});
