import { defineConfig } from '@playwright/test';
import appConfig from './playwright.config';

const url = 'http://127.0.0.1:4176';

export default defineConfig({
	...appConfig,
	testMatch: 'local-project.test.ts',
	grep: /development pagination trial/,
	metadata: { manuscriptPaginationTrial: true },
	use: { ...appConfig.use, baseURL: url },
	webServer: {
		command: 'pnpm build:locales && pnpm dev --host 127.0.0.1 --port 4176 --strictPort',
		url,
		timeout: 120000,
		reuseExistingServer: false,
	},
});
