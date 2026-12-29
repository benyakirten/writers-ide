import { writeFile } from 'node:fs/promises';
import {
	expect,
	test,
	type CDPSession,
	type Locator,
	type Page,
	type TestInfo,
} from '@playwright/test';
import { chooseFile, mockDesktop, type Call } from '../e2e/fixtures/local-project';
import { selectTextRange, useOffscreenPageRendering } from '../e2e/fixtures/pagination-selection';
import { attachReport, measure, memoryAt, passage } from './manuscript-benchmark-helpers';
import { installPaginationStepProbe, summarizePaginationSteps } from './paged-git-step-probe';
import { startRenderedPageWindow } from './paged-git-page-window';

const chapterCount = 96;
const chapters = Array.from({ length: chapterCount }, (_, index) => ({
	id: (index + 1).toString(16).padStart(32, '0'),
	title: `Chapter ${index + 1}`,
}));
const destination = chapters.at(-1)!;
type Containment = 'control' | 'layout' | 'offscreen';

const profileSteps = process.env.PAGED_GIT_RETENTION_STEPS === '1';
const workloads = [
	{ adjacent: 64, paragraphs: 48 },
	{ adjacent: 32, paragraphs: 192 },
	...(profileSteps ? [8, 16].map((adjacent) => ({ adjacent, paragraphs: 192 })) : []),
];

function opening(title: string): string {
	return `Opening of ${title}.`;
}

function chapterDocument(title: string, count: number) {
	const content = Array.from({ length: count }, (_, index) => ({
		type: 'paragraph',
		content:
			index === 0
				? [{ type: 'text', text: opening(title) }]
				: [
						{ type: 'text', text: `${title}, paragraph ${index + 1}. ${passage} ` },
						{ type: 'text', text: passage, marks: [{ type: 'italic' }] },
						{ type: 'text', text: ` ${passage}` },
					],
	}));
	return { type: 'doc', content };
}

function readIds(calls: readonly Call[]) {
	const reads = calls.filter(({ command }) => command === 'local_project_chapter');
	return reads.map(({ args }) => args?.id);
}

async function prepareWorkspace(page: Page, paragraphs: number) {
	const documents = new Map(
		chapters.map(({ id, title }) => [id, JSON.stringify(chapterDocument(title, paragraphs))]),
	);
	const calls = await mockDesktop(
		page,
		({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return { title: 'Generated retention benchmark', commit: 'a'.repeat(40), chapters };
				case 'local_project_chapter': {
					const body = documents.get(String(args?.id));
					if (!body) {
						throw new Error('Unexpected chapter ID.');
					}
					return body;
				}
				case 'local_project_close':
					return;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ gitUndoTrial: true },
	);
	await page.goto('/');
	await expect(page.getByRole('heading', { name: 'No project open' })).toBeVisible();
	await page.evaluate(() => document.fonts.ready.then(() => undefined));
	return { calls, documents };
}

async function openChapter(editor: Locator, outline: Locator, chapter: (typeof chapters)[number]) {
	const button = outline.getByRole('button', { name: chapter.title, exact: true });
	await button.click();
	await expect(button).toHaveAttribute('aria-current', 'true');
	await expect(editor.getByText(opening(chapter.title), { exact: true })).toBeAttached();
}

const rendererCounters = [
	'TaskDuration',
	'ScriptDuration',
	'LayoutDuration',
	'RecalcStyleDuration',
] as const;

async function rendererMetrics(cdp: CDPSession) {
	const { metrics } = await cdp.send('Performance.getMetrics');
	return new Map(metrics.map(({ name, value }) => [name, value]));
}

function rendererDelta(before: ReadonlyMap<string, number>, after: ReadonlyMap<string, number>) {
	return Object.fromEntries(
		rendererCounters.map((name) => {
			const start = before.get(name);
			const end = after.get(name);
			if (start === undefined || end === undefined) {
				throw new Error(`Missing Chromium renderer counter: ${name}`);
			}
			return [`${name}Ms`, (end - start) * 1000];
		}),
	);
}

async function traceCachedJump<T>(
	cdp: CDPSession,
	testInfo: TestInfo,
	measureJump: () => Promise<T>,
): Promise<T> {
	const traceEvents: unknown[] = [];
	function collect({ value }: { value: unknown[] }): void {
		for (const event of value) {
			traceEvents.push(event);
		}
	}
	cdp.on('Tracing.dataCollected', collect);
	const finished = new Promise<void>((resolve) =>
		cdp.once('Tracing.tracingComplete', () => resolve()),
	);
	await cdp.send('Tracing.start', {
		categories: 'devtools.timeline,blink.user_timing,disabled-by-default-devtools.timeline.stack',
	});
	try {
		return await measureJump();
	} finally {
		await cdp.send('Tracing.end');
		await finished;
		cdp.off('Tracing.dataCollected', collect);
		const path = testInfo.outputPath('cached-jump-trace.json');
		await writeFile(path, JSON.stringify({ traceEvents }));
		await testInfo.attach('cached-jump-trace', { path, contentType: 'application/json' });
	}
}

async function measureDestinationJump(
	page: Page,
	cdp: CDPSession | undefined,
	editor: Locator,
	outline: Locator,
	label: string,
	trace = false,
) {
	const button = outline.getByRole('button', { name: destination.title, exact: true });
	if (trace) {
		await editor.evaluate((element) => {
			performance.mark('retention:before-outline-reveal', {
				detail: {
					editorFocused: element === element.ownerDocument.activeElement,
					pages: element.childElementCount,
				},
			});
		});
	}
	const beforeReveal = cdp && (await rendererMetrics(cdp));
	const reveal = await measure(page, 'Scroll the outline button into view', () =>
		button.scrollIntoViewIfNeeded(),
	);
	const afterReveal = cdp && (await rendererMetrics(cdp));
	await button.evaluate(
		(element, { id, trace }) => {
			if (trace) {
				performance.mark('retention:after-outline-reveal');
			}
			const document = element.ownerDocument;
			let clicked: { time: number; inlineCatchUp: boolean } | undefined;
			const samples = Promise.withResolvers<{
				clickToMountMs: number;
				clickToSecondFrameMs: number;
				inlineCatchUpAtClick: boolean;
			}>();
			Reflect.set(window, 'pagedGitDestinationJump', samples.promise);

			const observer = new MutationObserver(() => {
				if (clicked === undefined) {
					return;
				}
				const openingPage = document.querySelector('[aria-label="Paged chapter"] > :first-child');
				if (openingPage?.getAttribute('data-chapter-start') !== id) {
					return;
				}
				if (trace) {
					performance.mark('retention:destination-mounted');
				}
				const { time: start, inlineCatchUp } = clicked;
				const clickToMountMs = performance.now() - start;
				observer.disconnect();
				requestAnimationFrame(() =>
					requestAnimationFrame(() => {
						samples.resolve({
							clickToMountMs,
							clickToSecondFrameMs: performance.now() - start,
							inlineCatchUpAtClick: inlineCatchUp,
						});
					}),
				);
			});
			const workspace = document.querySelector('[aria-label="Local project workspace"]');
			if (!workspace) {
				throw new Error('Expected the project workspace.');
			}
			observer.observe(workspace, { childList: true, subtree: true });
			element.addEventListener(
				'click',
				() => {
					const statuses = [...workspace.querySelectorAll('[role="status"]')];
					const inlineCatchUp = statuses.some((status) =>
						status.textContent?.includes('Catching up with document layout'),
					);
					clicked = { time: performance.now(), inlineCatchUp };
					if (trace) {
						performance.mark('retention:click-delivered');
					}
				},
				{ capture: true, once: true },
			);
		},
		{ id: destination.id, trace },
	);

	const timing = await measure(page, label, async () => {
		await openChapter(editor, outline, destination);
		await expect(editor.getByText(opening(destination.title), { exact: true })).toBeInViewport();
	});
	const browser = await page.evaluate(
		() =>
			Reflect.get(window, 'pagedGitDestinationJump') as Promise<{
				clickToMountMs: number;
				clickToSecondFrameMs: number;
				inlineCatchUpAtClick: boolean;
			}>,
	);
	const afterClick = cdp && (await rendererMetrics(cdp));
	return {
		...timing,
		...browser,
		outlineReveal: {
			...reveal,
			...(beforeReveal && afterReveal && rendererDelta(beforeReveal, afterReveal)),
		},
		activationRenderer: afterReveal && afterClick && rendererDelta(afterReveal, afterClick),
	};
}

async function checkpoint(
	page: Page,
	cdp: CDPSession | undefined,
	editor: Locator,
	calls: readonly Call[],
	documents: ReadonlyMap<string, string>,
	label: string,
	expectedMounted: number,
) {
	// Give the viewport's cooperative layout some time. This is not full-book layout completion.
	await page.evaluate(async () => {
		for (let frame = 0; frame < 4; frame++) {
			await new Promise(requestAnimationFrame);
		}
	});
	const memory = cdp && (await memoryAt(cdp, editor, label));
	const [mountedChapters, editorElements, pagePlaceholders] = await Promise.all([
		editor.locator('[data-chapter-start]').count(),
		editor.locator('*').count(),
		editor.locator('[data-page-placeholder]').count(),
	]);
	expect(mountedChapters).toBe(expectedMounted);
	const reads = readIds(calls);
	const servedJsonBytes = reads.reduce<number>(
		(total, id) => total + Buffer.byteLength(documents.get(String(id)) ?? ''),
		0,
	);
	return {
		...memory,
		label,
		mountedChapters,
		editorElements,
		pagePlaceholders,
		readRequests: reads.length,
		servedJsonBytes,
	};
}

async function verifyContainmentCopy(
	editor: Locator,
	paragraphs: number,
	containment: Containment,
	lastIndex = 1,
	windowed = false,
) {
	const firstOpening = opening(chapters[0].title);
	const lastOpening = opening(chapters[lastIndex].title);
	const geometry = await editor.getByText(lastOpening, { exact: true }).evaluate((paragraph) => {
		const page = paragraph.closest('.prosemirror-page')!;
		const bounds = page.getBoundingClientRect();
		const text = paragraph.getBoundingClientRect();
		return {
			contain: getComputedStyle(page).contain,
			contentVisibility: getComputedStyle(page).contentVisibility,
			width: bounds.width,
			height: bounds.height,
			openingX: text.left - bounds.left,
			openingY: text.top - bounds.top,
		};
	});
	expect(geometry.contain).toBe(containment === 'layout' ? 'layout' : 'none');
	expect(geometry.contentVisibility).toBe(containment === 'offscreen' ? 'auto' : 'visible');
	const end = await editor.getByText(lastOpening, { exact: true }).evaluate((paragraph) => {
		const root = paragraph.closest('[contenteditable]')!;
		const range = new Range();
		range.selectNodeContents(root);
		range.setEnd(paragraph, paragraph.childNodes.length);
		return range.toString().length;
	});
	await expect(editor.getByText(firstOpening, { exact: true })).toBeAttached();
	await selectTextRange(editor, end, 0);
	if (windowed) {
		const firstPage = editor.locator('.prosemirror-page').first();
		await expect(firstPage).toHaveCSS('content-visibility', 'visible');
	}
	const copied = await editor.evaluate((node) => {
		const clipboard = new DataTransfer();
		node.dispatchEvent(
			new ClipboardEvent('copy', { bubbles: true, cancelable: true, clipboardData: clipboard }),
		);
		return { text: clipboard.getData('text/plain'), html: clipboard.getData('text/html') };
	});
	const precedingChapters = chapters.slice(0, lastIndex);
	const precedingParagraphs = precedingChapters.flatMap(
		({ title }) => chapterDocument(title, paragraphs).content,
	);
	const precedingText = precedingParagraphs.map((paragraph) =>
		paragraph.content.map(({ text }) => text).join(''),
	);
	const expected = [...precedingText, lastOpening].join('\n\n');
	expect(copied.text).toBe(expected);
	expect(copied.html).toContain(`<em>${passage}</em>`);
	expect(copied.html).not.toMatch(/prosemirror-page|data-chapter-start/);
	return { geometry, copiedCharacters: copied.text.length };
}

for (const { adjacent, paragraphs } of workloads) {
	test(`${adjacent} adjacent chapters with ${paragraphs} paragraphs each`, async ({
		page,
		browserName,
	}, testInfo) => {
		const { calls, documents } = await prepareWorkspace(page, paragraphs);
		const stepProbe = profileSteps ? await installPaginationStepProbe(page) : undefined;
		const pageWindow =
			process.env.PAGED_GIT_RETENTION_PAGE_WINDOW === '1'
				? await startRenderedPageWindow(page)
				: undefined;
		const containment = process.env.PAGED_GIT_RETENTION_CONTAINMENT;
		if (containment === 'offscreen') {
			await useOffscreenPageRendering(page);
		} else if (containment === 'layout') {
			await page.addStyleTag({
				content: '[aria-label="Paged chapter"] > .prosemirror-page { contain: layout; }',
			});
		}
		const progressDialog = page.getByRole('dialog', { name: 'Catching up with document layout' });
		await page.addLocatorHandler(progressDialog, () => {
			throw new Error('Git Undo pagination should not open a catch-up modal.');
		});
		const cdp = browserName === 'chromium' ? await page.context().newCDPSession(page) : undefined;
		await cdp?.send('Performance.enable');
		const editor = page.getByRole('textbox', { name: 'Paged chapter', exact: true });
		const outline = page.getByRole('navigation', { name: 'Project outline' });
		const memory: Awaited<ReturnType<typeof checkpoint>>[] = [];
		const waypoints = [8, 16, 32, 64].filter((size) => size <= adjacent);
		async function sample(label: string, mounted: number): Promise<void> {
			memory.push(await checkpoint(page, cdp, editor, calls, documents, label, mounted));
		}

		await sample('No project', 0);
		await chooseFile(page, 'Open Project…');
		await expect(editor.getByText(opening(chapters[0].title), { exact: true })).toBeInViewport();
		await sample('First chapter', 1);
		expect(readIds(calls)).toEqual([chapters[0].id]);

		const directJump = await measureDestinationJump(
			page,
			cdp,
			editor,
			outline,
			'Jump to unread destination',
		);
		await sample('Same destination before traversal', 1);
		expect(readIds(calls)).toEqual([chapters[0].id, destination.id]);

		await openChapter(editor, outline, chapters[0]);
		for (let index = 1; index < adjacent; index++) {
			await openChapter(editor, outline, chapters[index]);
			const loaded = index + 1;
			if (waypoints.includes(loaded)) {
				await sample(`${loaded} adjacent chapters`, loaded);
			}
		}
		const loadedIds = chapters.slice(1, adjacent).map(({ id }) => id);
		const expectedReads = [chapters[0].id, destination.id, ...loadedIds];
		expect(readIds(calls)).toEqual(expectedReads);

		const boundedPages = process.env.WIDE_PROJECT_BOUNDED_PAGE_TRIAL === '1';
		if (boundedPages) {
			expect(memory.at(-1)?.pagePlaceholders).toBeGreaterThan(0);
		}
		const renderedWindow = await pageWindow?.evaluate((probe) => probe.snapshot());
		if (renderedWindow) {
			expect(renderedWindow.hidden).toBeGreaterThan(0);
		}
		const traceMode = process.env.PAGED_GIT_RETENTION_TRACE;
		const trace = !!cdp && (traceMode === '1' || traceMode === 'outline-focus');
		if (traceMode === 'outline-focus') {
			const current = outline.getByRole('button', {
				name: chapters[adjacent - 1].title,
				exact: true,
			});
			await current.evaluate((button) => button.focus({ preventScroll: true }));
			await expect(current).toBeFocused();
		}
		await stepProbe?.evaluate((probe) => probe.start());
		const measureCachedJump = () =>
			measureDestinationJump(
				page,
				cdp,
				editor,
				outline,
				'Return to cached destination',
				trace || !!stepProbe,
			);
		const cachedJump =
			trace && cdp
				? await traceCachedJump(cdp, testInfo, measureCachedJump)
				: await measureCachedJump();
		const stepCapture = await stepProbe?.evaluate((probe) => probe.stop());
		const paginationSteps =
			stepCapture &&
			summarizePaginationSteps(stepCapture.steps, stepCapture.frameTimes, stepCapture.clickTime);
		if (paginationSteps) {
			expect(paginationSteps.stepCount).toBeGreaterThan(0);
			console.table(paginationSteps.slowestGaps);
		}

		await sample('Same destination after traversal', 1);
		await openChapter(editor, outline, chapters[adjacent - 1]);
		await openChapter(editor, outline, chapters[0]);
		let containmentCheck: Awaited<ReturnType<typeof verifyContainmentCopy>> | undefined;
		if (pageWindow) {
			for (const chapter of chapters.slice(1, 4)) {
				await openChapter(editor, outline, chapter);
			}
			const firstPage = editor.locator('.prosemirror-page').first();
			const lastPage = editor.locator(`[data-chapter-start="${chapters[3].id}"]`);
			await expect(firstPage).toHaveCSS('content-visibility', 'hidden');
			await firstPage.evaluate((element) => element.scrollIntoView({ block: 'start' }));
			await expect(editor.getByText(opening(chapters[0].title), { exact: true })).toBeInViewport();
			await lastPage.evaluate((element) => element.scrollIntoView({ block: 'start' }));
			await expect(firstPage).toHaveCSS('content-visibility', 'hidden');
			containmentCheck = await verifyContainmentCopy(editor, paragraphs, 'control', 3, true);
			await openChapter(editor, outline, chapters[3]);
			await expect(firstPage).toHaveCSS('content-visibility', 'hidden');
			await openChapter(editor, outline, chapters[0]);
			await expect(editor.getByText(opening(chapters[0].title), { exact: true })).toBeInViewport();
		} else if (
			containment === 'layout' ||
			containment === 'control' ||
			containment === 'offscreen'
		) {
			await openChapter(editor, outline, chapters[1]);
			containmentCheck = await verifyContainmentCopy(editor, paragraphs, containment);
		}
		expect(readIds(calls)).toEqual(expectedReads);

		await chooseFile(page, 'Close Project');
		await expect(editor).toHaveCount(0);
		expect(readIds(calls)).toEqual(expectedReads);
		expect(calls.map(({ command }) => command)).toContain('local_project_close');
		await sample('After Close', 0);
		await chooseFile(page, 'Open Project…');
		await expect(editor.getByText(opening(chapters[0].title), { exact: true })).toBeInViewport();
		expect(readIds(calls)).toEqual([...expectedReads, chapters[0].id]);

		console.table(
			memory.map(
				({ label, mountedChapters, editorElements, jsHeapUsedBytes, domNodes, readRequests }) => ({
					label,
					mountedChapters,
					editorElements,
					heapMiB:
						jsHeapUsedBytes === undefined ? undefined : (jsHeapUsedBytes / 2 ** 20).toFixed(2),
					domNodes,
					readRequests,
				}),
			),
		);
		console.table([directJump, cachedJump]);

		await pageWindow?.evaluate((probe) => probe.stop());
		await attachReport(testInfo, {
			browserName,
			chapterCount,
			adjacent,
			paragraphs,
			sampleAfterFrames: 4,
			memory,
			directJump,
			cachedJump,
			traceMode,
			containment,
			containmentCheck,
			renderedWindow,
			boundedPages,
			paginationSteps,
			stepCapture,
		});
	});
}
