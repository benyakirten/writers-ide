import { defineConfig } from '@playwright/test';

const port = 4185;
const baseURL = `http://127.0.0.1:${port}`;
const outputDir = 'manuscript-performance-results';

export default defineConfig({
	testDir: 'performance',
	testMatch: 'manuscript-workspace.test.ts',
	fullyParallel: false,
	workers: 1,
	retries: 0,
	timeout: 120_000,
	reporter: [
		['list'],
		['json', { outputFile: `${outputDir}/report.json` }],
		['html', { outputFolder: 'manuscript-performance-report', open: 'never' }],
	],
	outputDir,
	use: {
		baseURL,
		browserName: 'chromium',
		viewport: { width: 1280, height: 900 },
		deviceScaleFactor: 1,
		trace: 'retain-on-failure',
	},
	webServer: {
		command: `pnpm build && pnpm preview --host 127.0.0.1 --port ${port} --strictPort`,
		url: baseURL,
		timeout: 180_000,
		reuseExistingServer: false,
	},
});
