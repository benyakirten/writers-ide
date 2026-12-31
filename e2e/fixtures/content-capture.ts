import type { Page } from '@playwright/test';
import type { CaptureProbe } from '../../src/lib/editor/local-project/content-capture';

type Mode = Parameters<CaptureProbe['request']>[0];
type Result = Awaited<ReturnType<CaptureProbe['request']>> | string;

declare global {
	interface Window {
		captureProbe: CaptureProbe;
		captureResults: Promise<Result>[];
	}
}

export async function captureFixture(page: Page, holdPin?: Promise<void>) {
	const pins: { commit: string; generation: number }[] = [];
	await page.exposeFunction('pinContent', async (position: (typeof pins)[number]) => {
		pins.push(position);
		await holdPin;
	});
	await page.addInitScript(() => {
		window.captureResults = [];
		Reflect.set(window, '__writersIdeCaptureFixture', {
			connect(probe: CaptureProbe) {
				window.captureProbe = probe;
			},
			pin: Reflect.get(window, 'pinContent'),
		});
	});

	function begin(mode: Mode = 'live') {
		return page.evaluate((mode) => {
			const result = window.captureProbe.request(mode).catch((error: Error) => error.message);
			window.captureResults.push(result);
			return window.captureResults.length - 1;
		}, mode);
	}

	function finish(index: number) {
		return page.evaluate((index) => window.captureResults[index], index);
	}

	return {
		pins,
		begin,
		finish,
		status: () => page.evaluate(() => window.captureProbe.status()),
		capture: async (mode?: Mode) => {
			const index = await begin(mode);
			return finish(index);
		},
	};
}
