import { writeFile } from 'node:fs/promises';
import { type CDPSession, type Locator, type Page, type TestInfo } from '@playwright/test';

export const chapterCount = 64;
export const paragraphsPerChapter = 24;
export const passage =
	'The lantern swung above the empty road as the last carriage carried a sealed letter across the valley before sunrise.';
export const chapters = Array.from({ length: chapterCount }, (_, index) => ({
	id: String(index + 1).padStart(32, '0'),
	title: `Chapter ${index + 1}`,
}));

export function generateBody(title: string) {
	const paragraphs = Array.from({ length: paragraphsPerChapter }, (_, index) => ({
		type: 'paragraph',
		content: [
			{ type: 'text', text: `${title} paragraph ${index + 1}: ${passage} ` },
			{ type: 'text', text: passage, marks: [{ type: 'italic' }] },
			{ type: 'text', text: ` ${passage}` },
		],
	}));
	return {
		type: 'doc',
		content: [
			{ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: title }] },
			...paragraphs.slice(0, 12),
			{ type: 'pageEnd' },
			...paragraphs.slice(12),
		],
	};
}

export async function measure(page: Page, label: string, action: () => Promise<void>) {
	await page.evaluate(() => {
		let maxFrameGap = 0;
		let previous = performance.now();
		let frame = 0;
		function sample(now: number) {
			maxFrameGap = Math.max(maxFrameGap, now - previous);
			previous = now;
			frame = requestAnimationFrame(sample);
		}
		frame = requestAnimationFrame(sample);
		Reflect.set(window, 'stopManuscriptFrameProbe', () => {
			cancelAnimationFrame(frame);
			return maxFrameGap;
		});
	});
	const start = performance.now();
	await action();
	const elapsedMs = performance.now() - start;
	const maxFrameGapMs = await page.evaluate(async () => {
		await new Promise(requestAnimationFrame);
		await new Promise(requestAnimationFrame);
		return Reflect.get(window, 'stopManuscriptFrameProbe')() as number;
	});
	return { label, elapsedMs, maxFrameGapMs };
}

export async function memoryAt(cdp: CDPSession, editor: Locator, label: string) {
	await cdp.send('HeapProfiler.collectGarbage');
	const heap = await cdp.send('Runtime.getHeapUsage');
	const dom = await cdp.send('Memory.getDOMCounters');
	const editorBlocks = await editor.locator(':scope > *').count();
	return {
		label,
		jsHeapUsedBytes: heap.usedSize,
		embedderHeapUsedBytes: heap.embedderHeapUsedSize,
		domNodes: dom.nodes,
		editorBlocks,
	};
}

export async function focusParagraphStart(paragraph: Locator) {
	await paragraph.evaluate((element) => {
		const editor = element.closest<HTMLElement>('[contenteditable=true]');
		const text = element.firstChild;
		if (!editor || !(text instanceof Text)) {
			throw new Error('Expected an editable paragraph with opening text.');
		}
		editor.focus();
		window.getSelection()?.collapse(text, 0);
	});
}

export async function attachReport(testInfo: TestInfo, report: object) {
	const path = testInfo.outputPath('manuscript-benchmark.json');
	await writeFile(path, JSON.stringify(report, null, 2));
	await testInfo.attach('manuscript-benchmark', { path, contentType: 'application/json' });
}
