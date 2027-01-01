import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { arch, cpus, platform, release, totalmem } from 'node:os';
import { chromium } from '@playwright/test';
import { browserPage, workspaceBuild } from './workspace-build.mjs';

const assets = await workspaceBuild('word-count/measurements.ts');
const cases = [
	[50, 2],
	[100, 2],
	[100, 2000],
];
const browser = await chromium.launch();
const samples = [];
const environment = {
	browser: browser.version(),
	node: process.version,
	platform: platform(),
	release: release(),
	arch: arch(),
	cpu: cpus()[0].model,
	ramBytes: totalmem(),
};

async function heap(page) {
	const session = await page.context().newCDPSession(page);
	try {
		await session.send('HeapProfiler.collectGarbage');
		const { usedSize, backingStorageSize } = await session.send('Runtime.getHeapUsage');
		return { usedSize, backingStorageSize };
	} finally {
		await session.detach();
	}
}

async function run(size, words, analysis) {
	const editor = await browserPage(browser, assets);
	const reader = await browserPage(browser, assets);
	const page = editor.page;
	try {
		await reader.page.goto('https://reader.invalid/');
		await page.goto('https://editor.invalid/');
		await page.bringToFront();
		const app = await page.evaluateHandle(
			async ({ size, analysis }) => {
				const { editor } = await import('/workspace.js');
				return editor(size, analysis);
			},
			{ size, analysis },
		);
		await reader.page.exposeFunction('pin', (notice) =>
			app.evaluate((editor, value) => editor.capture(value), notice),
		);
		await reader.page.exposeFunction('deliver', (message) =>
			app.evaluate((editor, value) => editor.deliver(value), message),
		);
		const counter = await reader.page.evaluateHandle(
			async ({ size, words, analysis }) => {
				const { counter } = await import('/workspace.js');
				return analysis
					? counter(size, words, { capture: window.pin, deliver: window.deliver })
					: null;
			},
			{ size, words, analysis },
		);
		const memory = async () => ({ editor: await heap(page), consumer: await heap(reader.page) });
		const before = await memory();
		const passes = [];
		const seed = (size - 1) * words + 2;
		async function measure(mode, reads, revision, outcome = 'shown') {
			const pass = await counter.evaluate(
				(counter, mode) => counter.pending ?? counter.pass(mode),
				mode,
			);
			if (outcome === 'stale') {
				await counter.evaluate((counter) => {
					delete counter.pending;
				});
			}
			assert.equal(pass.mode, mode);
			assert.equal(pass.total, seed + revision);
			assert.equal(pass.revision, revision);
			assert.equal(pass.receipt, outcome);
			assert.equal(pass.reads, reads);
			assert.equal(pass.requests, reads + 3);
			assert.equal(pass.frames, mode === 'recorded' ? 0 : revision === 2 ? 2 : 1);
			passes.push(pass);
		}
		async function type(index, text) {
			// Align the start of each gesture, not the end of the editor work.
			await page.evaluate(() => new Promise(requestAnimationFrame));
			await page.keyboard.insertText(text);
			await app.evaluate((editor, index) => editor.typed(index), index);
		}
		if (analysis) {
			await measure('live', size, 0);
			// Wait for a read in the second pass, not a timer or an assumed scan rate.
			await counter.evaluate((counter) => {
				counter.pending = counter.pass('recorded');
			});
			await reader.page.waitForFunction((counter) => counter.reads() > 0, counter);
		}
		await type(1, ' extra');
		if (analysis) {
			await measure('recorded', size, 0, 'stale');
			await measure('live', 1, 1);
			await measure('recorded', 1, 1);
		}
		await type(2, ' again');
		if (analysis) {
			await measure('live', 1, 2);
		}
		await app.evaluate((editor) => editor.record());
		if (analysis) {
			await measure('recorded', 1, 2);
			assert.equal(await page.locator('output').textContent(), [seed + 2, seed + 2].join('/'));
		}
		const after = await memory();
		const { records, timings } = await app.evaluate((editor) => editor.finish());
		if (analysis) {
			await counter.evaluate((counter) => counter.stop());
		}
		assert.deepEqual([...editor.errors, ...reader.errors], []);
		return { records, sample: { size, words, analysis, timings, before, after, passes } };
	} finally {
		await reader.page.close();
		await page.close();
	}
}

try {
	for (const [size, words] of cases) {
		for (let pair = 0; pair < 4; pair++) {
			let baseline;
			for (const analysis of pair % 2 ? [true, false] : [false, true]) {
				const { records, sample } = await run(size, words, analysis);
				if (baseline && !records.every((value, i) => value === baseline[i])) {
					throw new Error('Recording groups differ across paired trials');
				}
				baseline = records;
				samples.push({ pair, ...sample });
			}
		}
	}
} finally {
	await browser.close();
}

function median(values) {
	const sorted = values.toSorted((a, b) => a - b);
	const mid = sorted.length / 2;
	return (sorted[mid - 1] + sorted[mid]) / 2;
}

const medians = [];
for (const [size, words] of cases) {
	for (const analysis of [false, true]) {
		const group = samples.filter(
			(s) => s.size === size && s.words === words && s.analysis === analysis,
		);
		const typical = (project) => median(group.map(project));
		medians.push({
			size,
			words,
			analysis,
			acceptedMs: typical((s) => s.timings[0].acceptedMs),
			secondFrameMs: typical((s) => s.timings[0].secondFrameMs),
			flushToRequestMs: typical((s) => s.timings[0].flushToRequestMs),
			editorHeapDelta: typical((s) => s.after.editor.usedSize - s.before.editor.usedSize),
			consumerHeapDelta: typical((s) => s.after.consumer.usedSize - s.before.consumer.usedSize),
			coldLiveMs: analysis ? typical((s) => s.passes[0].elapsedMs) : null,
			pendingLiveMs: analysis ? typical((s) => s.passes[4].elapsedMs) : null,
		});
	}
}
console.table(medians);
const directory = new URL('../../performance-results/', import.meta.url);
await mkdir(directory, { recursive: true });
const report = new URL('word-count.json', directory);
await writeFile(report, JSON.stringify({ environment, medians, samples }, null, 2));
console.log(
	'Wrote',
	samples.length,
	'controlled browser samples to performance-results/word-count.json',
);
