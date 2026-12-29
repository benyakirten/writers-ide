import { expect, test, type CDPSession, type Locator, type Page } from '@playwright/test';
import { chooseFile, mockDesktop, type Call } from '../e2e/fixtures/local-project';
import { attachReport, measure, memoryAt, passage } from './manuscript-benchmark-helpers';

const chapterCount = 96;
const chapters = Array.from({ length: chapterCount }, (_, index) => ({
	id: (index + 1).toString(16).padStart(32, '0'),
	title: `Chapter ${index + 1}`,
}));
const destination = chapters.at(-1)!;
const workloads = [
	{ adjacent: 64, paragraphs: 48 },
	{ adjacent: 32, paragraphs: 192 },
];

function opening(title: string): string {
	return `Opening of ${title}.`;
}

function chapterBody(title: string, count: number): string {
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
	return JSON.stringify({ type: 'doc', content });
}

function readIds(calls: readonly Call[]) {
	const reads = calls.filter(({ command }) => command === 'local_project_chapter');
	return reads.map(({ args }) => args?.id);
}

async function prepareWorkspace(page: Page, paragraphs: number) {
	const documents = new Map(chapters.map(({ id, title }) => [id, chapterBody(title, paragraphs)]));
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

async function measureDestinationJump(
	page: Page,
	cdp: CDPSession,
	editor: Locator,
	outline: Locator,
	label: string,
) {
	const button = outline.getByRole('button', { name: destination.title, exact: true });
	const beforeReveal = await rendererMetrics(cdp);
	const reveal = await measure(page, 'Scroll the outline button into view', () =>
		button.scrollIntoViewIfNeeded(),
	);
	const afterReveal = await rendererMetrics(cdp);
	await button.evaluate((element, id) => {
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
			},
			{ capture: true, once: true },
		);
	}, destination.id);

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
	const afterClick = await rendererMetrics(cdp);
	return {
		...timing,
		...browser,
		outlineReveal: { ...reveal, ...rendererDelta(beforeReveal, afterReveal) },
		activationRenderer: rendererDelta(afterReveal, afterClick),
	};
}

async function checkpoint(
	page: Page,
	cdp: CDPSession,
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
	const memory = await memoryAt(cdp, editor, label);
	const [mountedChapters, editorElements] = await Promise.all([
		editor.locator('[data-chapter-start]').count(),
		editor.locator('*').count(),
	]);
	expect(mountedChapters).toBe(expectedMounted);
	const reads = readIds(calls);
	const servedJsonBytes = reads.reduce<number>(
		(total, id) => total + Buffer.byteLength(documents.get(String(id)) ?? ''),
		0,
	);
	return {
		...memory,
		mountedChapters,
		editorElements,
		readRequests: reads.length,
		servedJsonBytes,
	};
}

for (const { adjacent, paragraphs } of workloads) {
	test(`${adjacent} adjacent chapters with ${paragraphs} paragraphs each`, async ({
		page,
	}, testInfo) => {
		const { calls, documents } = await prepareWorkspace(page, paragraphs);
		const progressDialog = page.getByRole('dialog', { name: 'Catching up with document layout' });
		await page.addLocatorHandler(progressDialog, () => {
			throw new Error('Git Undo pagination should not open a catch-up modal.');
		});
		const cdp = await page.context().newCDPSession(page);
		await cdp.send('Performance.enable');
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

		const cachedJump = await measureDestinationJump(
			page,
			cdp,
			editor,
			outline,
			'Return to cached destination',
		);

		await sample('Same destination after traversal', 1);
		await openChapter(editor, outline, chapters[adjacent - 1]);
		await openChapter(editor, outline, chapters[0]);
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
					heapMiB: (jsHeapUsedBytes / 2 ** 20).toFixed(2),
					domNodes,
					readRequests,
				}),
			),
		);
		console.table([directJump, cachedJump]);

		await attachReport(testInfo, {
			chapterCount,
			adjacent,
			paragraphs,
			sampleAfterFrames: 4,
			memory,
			directJump,
			cachedJump,
		});
	});
}
