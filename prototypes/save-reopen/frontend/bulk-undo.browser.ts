import { expect, test } from '@playwright/test';
import type { IncrementalCatalog, IncrementalItem } from './incremental-protocol';

declare global {
	interface Window {
		invokeBulkUndoTestBridge: NonNullable<Window['__TAURI__']>['core']['invoke'];
	}
}

test.use({ reducedMotion: 'reduce' });

const titles = { chapter: 'Chapter Five', 'chapter-6': 'Chapter Six' };
const olderSix = 'This is the earlier Chapter Six.';

function catalog(point: number): IncrementalCatalog {
	const version = point === 62 ? 62 : 1;
	const items: IncrementalItem[] = [];
	for (let book = 0; book < 3; book++) {
		const parentId = `book-${book}`;
		items.push({
			id: parentId,
			title: parentId,
			kind: 'book',
			bodyVersion: null,
			parentId: null,
			position: book,
		});
		for (let position = 0; position < 24; position++) {
			const defaultId = `${parentId}-chapter-${position}`;
			const id =
				book === 0 && position === 4
					? 'chapter'
					: book === 0 && position === 5
						? 'chapter-6'
						: defaultId;
			const title = id === 'chapter' || id === 'chapter-6' ? titles[id] : defaultId;
			items.push({ id, title, kind: 'chapter', bodyVersion: version, parentId, position });
		}
	}
	for (let position = 3; position < 5; position++) {
		const id = `research-${position}`;
		items.push({ id, title: id, kind: 'note', bodyVersion: 1, parentId: null, position });
	}
	return { point, revision: 62, savedPoint: 62, parent: point - 1, readMs: 0, items };
}

function chapterBody(point: number, itemId: string, extraParagraphs = 0) {
	const paragraphs = [itemId === 'chapter' ? 'This is the earlier Chapter Five.' : olderSix];
	for (let index = 0; index < extraParagraphs; index++) {
		paragraphs.push(`Extra paragraph ${index + 1}.`);
	}
	if (point === 62) {
		paragraphs.push('Bulk edit at point 62.');
	}
	const blocks = paragraphs.map((text) => ({
		type: 'paragraph',
		content: [{ type: 'text', text }],
	}));
	return { version: point === 62 ? 62 : 1, text: JSON.stringify(blocks), readMs: 0 };
}

test('Bulk Undo clears the chapter while loading and keeps the switched chapter after a late response', async ({
	page,
}) => {
	const calls: unknown[][] = [];
	const reports: Record<string, unknown>[] = [];
	let releaseSix!: () => void;
	const gate = new Promise<void>((resolve) => {
		releaseSix = resolve;
	});
	async function invoke(command: string, args: Record<string, unknown>) {
		switch (command) {
			case 'incremental_catalog': {
				calls.push([command, args.point ?? null]);
				return catalog(Number(args.point ?? 62));
			}
			case 'incremental_body': {
				const { point, itemId } = args;
				calls.push([command, point, itemId]);
				if (point === 61 && itemId === 'chapter-6') {
					await gate;
				}
				return chapterBody(Number(point), String(itemId));
			}
			case 'finish_smoke':
				reports.push(args);
				return;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	}

	await page.exposeFunction('invokeBulkUndoTestBridge', invoke);
	await page.addInitScript(() => {
		window.__WIDE_INCREMENTAL_BULK_UNDO__ = true;
		window.__WIDE_FIXTURE_SMOKE__ = true;
		window.__TAURI__ = { core: { invoke: window.invokeBulkUndoTestBridge } };
	});
	await page.goto('/');
	const view = page.getByRole('region', { name: 'Chapter Six' });
	const editor = view.locator('.ProseMirror');
	try {
		const status = view.getByRole('status');
		const spinner = status.locator('.loading-spinner');
		await expect(status).toHaveText('Loading Chapter Six…');
		await expect(spinner).toBeVisible();
		await expect(spinner).toHaveCSS('transform', 'none');
		await expect(editor).toHaveCount(0);
		const screenshot = await status.screenshot();
		await test
			.info()
			.attach('chapter-loading-before-delivery', { body: screenshot, contentType: 'image/png' });
	} finally {
		releaseSix();
	}
	await expect.poll(() => reports.length).toBe(1);
	const { error, measurements } = reports[0];
	expect(error).toBeNull();
	const report: unknown = JSON.parse(String(measurements));
	expect(report).toEqual({
		changedChapterVersions: 72,
		loadingIndicators: ['outline', 'chapter'],
		bodyRequests: [
			[62, 'chapter'],
			[61, 'chapter'],
			[61, 'chapter-6'],
		],
		catalogRequests: [null, 61],
		ignoredLoads: 1,
		workingPoint: 61,
		savedPoint: 62,
	});
	await expect(editor).toHaveText(olderSix);
	await expect(page.locator('.loading-spinner')).toHaveCount(0);
	expect(calls).toEqual([
		['incremental_catalog', null],
		['incremental_body', 62, 'chapter'],
		['incremental_catalog', 61],
		['incremental_body', 61, 'chapter'],
		['incremental_body', 61, 'chapter-6'],
		['incremental_catalog', null],
	]);
});

for (const presentation of [
	'mounted',
	'detached',
	'state-only',
	'layout-capped',
	'scroll-layout',
] as const) {
	test(`Bulk Undo benchmark restores the same chapter with presentation ${presentation}`, async ({
		page,
	}) => {
		const reports: Record<string, unknown>[] = [];
		const extraParagraphs = 85;
		const mounted = presentation !== 'detached' && presentation !== 'state-only';
		await page.exposeFunction(
			'invokeBulkUndoTestBridge',
			(command: string, args: Record<string, unknown>) => {
				switch (command) {
					case 'incremental_catalog':
						return catalog(Number(args.point ?? 62));
					case 'incremental_body':
						return chapterBody(Number(args.point), String(args.itemId), extraParagraphs);
					case 'finish_smoke':
						reports.push(args);
						return;
					default:
						throw new Error(`Unexpected command: ${command}`);
				}
			},
		);
		await page.addInitScript((presentation) => {
			window.__WIDE_INCREMENTAL_BULK_UNDO__ = true;
			window.__WIDE_BULK_UNDO_BENCHMARK__ = { profile: 'baseline', presentation };
			window.__TAURI__ = { core: { invoke: window.invokeBulkUndoTestBridge } };
		}, presentation);
		await page.goto('/');
		await expect.poll(() => reports.length).toBe(1);
		const { error, measurements } = reports[0];
		expect(error).toBeNull();
		const report: unknown = JSON.parse(String(measurements));
		expect(report).toMatchObject({
			presentation,
			chapterVersion: 1,
			chapterBytes: new TextEncoder().encode(chapterBody(61, 'chapter', extraParagraphs).text)
				.length,
			catalogRequests: [null, 61],
			bodyRequests: [
				[62, 'chapter'],
				[61, 'chapter'],
			],
			undoToMountMs: mounted ? expect.any(Number) : null,
			reveal:
				presentation === 'layout-capped'
					? expect.objectContaining({ initialBlocksLaidOut: 40, totalBlocks: 86 })
					: null,
			scrollReveal:
				presentation === 'scroll-layout'
					? expect.objectContaining({
							initialBlocks: 40,
							totalBlocks: 86,
							batches: 2,
							blocksPerBatch: 40,
						})
					: null,
			editorViewConstructMs: presentation === 'state-only' ? null : expect.any(Number),
			editorElements: presentation === 'state-only' ? null : expect.any(Number),
		});
		const pane = page.getByRole('region', { name: 'Chapter Five' });
		await expect(pane).toHaveAttribute('data-point', '61');
		await expect(pane.locator('.ProseMirror')).toHaveCount(mounted ? 1 : 0);
		if (presentation === 'layout-capped') {
			await expect(pane.getByText('Extra paragraph 85.')).toBeVisible();
			await expect(pane.locator('.bulk-undo-layout-capped')).toHaveCount(0);
		}
		if (presentation === 'scroll-layout') {
			const scroller = pane.getByRole('region', { name: 'Scrollable chapter text' });
			await expect(scroller).toHaveAttribute('data-revealed-blocks', '86');
			await expect(scroller.getByText('Extra paragraph 85.')).toBeVisible();
		}
		await expect(pane.locator('[data-chapter-presentation="state-only"]')).toHaveCount(
			presentation === 'state-only' ? 1 : 0,
		);
	});
}
