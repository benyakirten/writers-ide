import { expect, test, type Page } from '@playwright/test';

type Fault = 'typed-array' | 'different-text' | 'wrong-byte-count';
type SmokeResult = { error: string | null; measurements: string | null };

declare global {
	interface Window {
		transferTestCalls: string[];
		transferTestResult?: SmokeResult;
	}
}

const texts = {
	small: JSON.stringify(['Élan 🌊 e\u0301', 'A quote: " and a backslash: \\']),
	large: JSON.stringify(['Élan 🌊 e\u0301'.repeat(1000)]),
};

async function installBridge(page: Page, fault?: Fault) {
	await page.addInitScript(
		({ small, large, fault }) => {
			window.__WIDE_INCREMENTAL_TRANSFER_BENCHMARK__ = true;
			window.__WIDE_FIXTURE_SMOKE__ = true;
			window.transferTestCalls = [];
			const encoder = new TextEncoder();
			const control = {
				smallBytes: encoder.encode(small).byteLength,
				largeBytes: encoder.encode(large).byteLength,
			};
			let pending = false;
			window.__TAURI__ = { core: { invoke } };

			async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
				if (pending) {
					throw new Error('Overlapping benchmark invokes');
				}
				pending = true;
				try {
					await Promise.resolve();
					return respond(command, args) as T;
				} finally {
					pending = false;
				}
			}

			function respond(command: string, args?: Record<string, unknown>): unknown {
				const size = args?.size;
				window.transferTestCalls.push(size === undefined ? command : `${command}:${size}`);
				if (command === 'finish_smoke') {
					window.transferTestResult = args as SmokeResult;
					return;
				}
				if (command === 'transfer_benchmark_control') {
					return control;
				}
				if (size !== 'small' && size !== 'large') {
					throw new Error(`Unexpected benchmark request: ${command}`);
				}
				const text = size === 'small' ? small : large;
				if (command === 'transfer_benchmark_json') {
					return { version: 44, text, readMs: 0 };
				}
				if (command === 'transfer_benchmark_raw') {
					if (fault === 'different-text') {
						return encoder.encode(text.replace('É', 'È')).buffer;
					}
					if (fault === 'wrong-byte-count') {
						return encoder.encode(text + ' ').buffer;
					}
					const bytes = encoder.encode(text);
					return fault === 'typed-array' ? bytes : bytes.buffer;
				}
				throw new Error(`Unexpected benchmark request: ${command}`);
			}
		},
		{ ...texts, fault },
	);
}

test('isolates, rotates and reports the verified transfer samples', async ({ page }) => {
	await installBridge(page);
	await page.goto('/');
	await expect.poll(() => page.evaluate(() => window.transferTestResult?.error)).toBeNull();
	await expect(page.getByRole('heading', { name: 'Tauri response benchmark' })).toBeVisible();
	await expect(page.locator('.ProseMirror')).toHaveCount(0);

	const commands = [
		'transfer_benchmark_control',
		'transfer_benchmark_json:small',
		'transfer_benchmark_raw:small',
		'transfer_benchmark_json:large',
		'transfer_benchmark_raw:large',
	];
	const calls = await page.evaluate(() => window.transferTestCalls);
	expect(calls.slice(0, 3)).toEqual([commands[0], commands[1], commands[3]]);
	const expectedRounds = Array.from({ length: 9 }, (_, round) => {
		const start = round % commands.length;
		return [...commands.slice(start), ...commands.slice(0, start)];
	});
	expect(calls.slice(3, -1)).toEqual(expectedRounds.flat());
	expect(calls.at(-1)).toBe('finish_smoke');

	const measurements = await page.evaluate(() => window.transferTestResult?.measurements ?? '');
	expect(Buffer.byteLength(measurements, 'utf8')).toBeLessThanOrEqual(16 * 1024);
	const report = JSON.parse(measurements);
	expect(report).toMatchObject({ warmupRounds: 2, recordedRounds: 7 });
	expect(report.samples).toHaveLength(35);
	const variants = ['control', 'small-json', 'small-raw', 'large-json', 'large-raw'];
	for (const [index, variant] of variants.entries()) {
		const samples: { round: number; invokeMs: number; textReadyMs?: number; decodeMs?: number }[] =
			report.samples.filter((sample: { variant: string }) => sample.variant === variant);
		expect(samples.map((sample) => sample.round)).toEqual([1, 2, 3, 4, 5, 6, 7]);
		const invoke = samples.map((sample) => sample.invokeMs);
		const sorted = invoke.toSorted((a, b) => a - b);
		const utf8TextBytes =
			index === 0 ? null : Buffer.byteLength(index < 3 ? texts.small : texts.large);
		expect(report.summaries[index]).toMatchObject({
			variant,
			utf8TextBytes,
			invokeMs: { min: sorted[0], median: sorted[3], max: sorted[6] },
		});
		for (const sample of samples) {
			expect(sample.invokeMs).toBeGreaterThanOrEqual(0);
			if (index === 0) {
				expect(sample).not.toHaveProperty('textReadyMs');
			} else {
				expect(sample.textReadyMs).toBeGreaterThanOrEqual(sample.invokeMs);
			}
			if (variant.endsWith('-raw')) {
				expect(sample.decodeMs).toBeGreaterThanOrEqual(0);
			} else {
				expect(sample).not.toHaveProperty('decodeMs');
			}
		}
	}
});

const faults = [
	['typed-array', 'Expected an ArrayBuffer for the small raw response.'],
	['different-text', 'small raw response did not match the startup UTF-8 reference.'],
	['wrong-byte-count', 'small raw response did not match the startup UTF-8 reference.'],
] as const;

for (const [fault, message] of faults) {
	test(`fails smoke rather than reporting invalid raw responses: ${fault}`, async ({ page }) => {
		await installBridge(page, fault);
		await page.goto('/');
		await expect
			.poll(() => page.evaluate(() => window.transferTestResult))
			.toEqual({ error: `Error: ${message}`, measurements: null });
	});
}
