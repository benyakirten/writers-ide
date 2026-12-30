import { expect, test, type Page } from '@playwright/test';

type Layout = {
	pages: number;
	peers: number;
	overflowingPages: number;
	raw: string;
	authored: string;
};
type Result = {
	authoredBaseline: string;
	withoutExplicitBreak: string;
	narrow: Layout;
	wide: Layout;
	bootstrap: { singlePage: boolean; matchesInput: boolean };
	reopened: Layout;
};

test('two real layouts and a reopened chapter preserve the same authored content', async ({
	page,
}) => {
	await page.goto('/?case=authored-content');
	await page.getByRole('button', { name: 'Compare layouts' }).click();
	const output = page.getByTestId('authored-content-result');
	await expect(output).not.toHaveText('');
	const proof: Result = JSON.parse((await output.textContent()) ?? '');

	expect(proof.narrow.pages).toBeGreaterThan(proof.wide.pages);
	expect(proof.wide.peers).toBeGreaterThan(0);
	expect(proof.narrow.peers).toBeGreaterThan(proof.wide.peers);
	expect(proof.narrow.raw).not.toBe(proof.wide.raw);
	for (const layout of [proof.narrow, proof.wide, proof.reopened]) {
		expect(layout.overflowingPages).toBe(0);
		expect(layout.authored).toBe(proof.authoredBaseline);
	}
	expect(proof.bootstrap).toEqual({ singlePage: true, matchesInput: true });
	expect(proof.reopened.pages).toBe(proof.narrow.pages);
	expect(JSON.parse(proof.narrow.authored)).toEqual([
		expect.objectContaining({
			type: 'paragraph',
			attrs: { indent: 2, align: 'center' },
			content: [expect.objectContaining({ type: 'text', marks: [{ type: 'bold' }] })],
		}),
		{ type: 'pageEnd' },
		expect.objectContaining({
			type: 'paragraph',
			content: [
				{ type: 'text', marks: [{ type: 'italic' }], text: 'The next passage starts here.' },
			],
		}),
	]);
	expect(proof.withoutExplicitBreak).not.toBe(proof.authoredBaseline);
});

test('a split heading has no continuation marker for storage to recover', async ({ page }) => {
	await page.goto('/?case=authored-content');
	await page.getByRole('button', { name: 'Check split heading' }).click();
	const output = page.getByTestId('authored-heading-result');
	await expect(output).not.toHaveText('');
	const proof: { baseline: string; narrow: Layout } = JSON.parse(
		(await output.textContent()) ?? '',
	);

	expect(proof.narrow.pages).toBeGreaterThan(1);
	expect(proof.narrow.peers).toBe(0);
	expect(proof.narrow.overflowingPages).toBe(0);
	expect(JSON.parse(proof.baseline)).toHaveLength(1);
	const blocks: { type: string }[] = JSON.parse(proof.narrow.authored);
	expect(blocks.length).toBeGreaterThan(1);
	expect(blocks.every(({ type }) => type === 'heading')).toBe(true);
});

const chapterPages = '.viewport .prosemirror-page';

function probeButton(page: Page, name: string) {
	return page.getByRole('button', { name, exact: true });
}

type ChapterPagination = {
	settled: boolean;
	pages: number;
	viewedPage: number;
	paginatedTo: number;
	undoDepth: number;
	pageWidth: number;
	markers?: { blanks: number; splits: number; reunions: number };
	document: unknown;
	reflowChanges?: { type: string; before: { blank: number }; after: { blank: number } }[];
};

async function settleChapter(page: Page, entireChapter = false): Promise<ChapterPagination> {
	const report = page.getByTestId('project-page-state');
	const viewport = page.getByTestId('project-page-viewport');
	async function inspect() {
		if (entireChapter) {
			await viewport.evaluate((element, selector) => {
				const lastPage = element.querySelectorAll(selector);
				const last = lastPage[lastPage.length - 1];
				if (last) {
					element.scrollTop +=
						last.getBoundingClientRect().top - element.getBoundingClientRect().top;
				}
			}, '.prosemirror-page');
		}
		await probeButton(page, 'Inspect chapter pagination').click();
		const state: ChapterPagination = JSON.parse((await report.textContent()) || '{}');
		return state;
	}
	let snapshot: ChapterPagination | undefined;
	await expect
		.poll(
			async () => {
				snapshot = await inspect();
				return {
					settled: snapshot.settled,
					remaining: entireChapter ? snapshot.pages - snapshot.paginatedTo : 0,
				};
			},
			{ timeout: 12000 },
		)
		.toEqual({ settled: true, remaining: 0 });
	return snapshot!;
}

async function chapterCapture(page: Page) {
	await probeButton(page, 'Capture candidate').click();
	const capture = page.getByTestId('project-page-capture');
	await expect(capture).not.toHaveText('');
	return JSON.parse((await capture.textContent())!);
}

test('the original editor reopens a supported project chapter with its edit and explicit break at a fixed width', async ({
	page,
}) => {
	await page.goto('/?case=paginated-project-chapter');
	const source = page.getByTestId('project-page-source');
	await expect(source).not.toHaveText('');
	const original = JSON.parse((await source.textContent())!);
	await settleChapter(page);
	const pages = page.locator(chapterPages);
	await expect(pages.first().locator('.prosemirror-page-end')).toHaveCount(1);
	await expect(pages.nth(1).locator('em')).toContainText('The lantern swung');
	const title = pages.first().getByRole('heading', { name: 'First chapter' });
	await title.click({ position: { x: 200, y: 8 } });
	await page.keyboard.insertText(' edited');
	await expect(pages.first().getByRole('heading')).toHaveText('First chapter edited');

	const edited = structuredClone(original);
	edited.content[0].content[0].text = 'First chapter edited';
	await probeButton(page, 'Undo chapter edit').click();
	await settleChapter(page);
	expect(await chapterCapture(page)).toEqual(original);
	await probeButton(page, 'Redo chapter edit').click();
	await settleChapter(page);
	expect(await chapterCapture(page)).toEqual(edited);

	await probeButton(page, 'Open second chapter').click();
	await settleChapter(page);
	await expect(pages.getByRole('heading', { name: 'Second chapter' })).toBeVisible();
	const second = await chapterCapture(page);
	expect(second.content[1].content[0].text).toBe('A different chapter.');
	await probeButton(page, 'Open first chapter').click();
	await settleChapter(page);
	await expect(pages.first().getByRole('heading')).toHaveText('First chapter edited');
	await expect(pages.first().locator('.prosemirror-page-end')).toHaveCount(1);
	expect(await chapterCapture(page)).toEqual(edited);
});

type ChapterBlock = {
	type: string;
	content?: { text: string; marks?: unknown[] }[];
};

function expectExtraParagraphs(
	projected: { content: ChapterBlock[] },
	original: { content: ChapterBlock[] },
): void {
	expect(projected.content.slice(0, 4)).toEqual(original.content.slice(0, 4));
	const fragments = projected.content.slice(4);
	// Reflow can split the text or leave an empty paragraph. The authored structure
	// must differ, but the exact number of projected paragraphs is not portable.
	expect(fragments.length).toBeGreaterThan(1);
	const last = fragments.at(-1);
	let textFragments = fragments;
	if (!last?.content) {
		expect(last).toEqual({ type: 'paragraph' });
		textFragments = fragments.slice(0, -1);
	}
	const text = textFragments.map((block) => {
		expect(block).toEqual({
			type: 'paragraph',
			content: [{ type: 'text', marks: [{ type: 'italic' }], text: expect.any(String) }],
		});
		const fragment = block.content![0].text;
		expect(fragment).not.toBe('');
		return fragment;
	});
	expect(text.join('')).toBe(original.content[4].content?.[0].text);
}

test('a resized chapter can project extra paragraphs after Undo in the original editor', async ({
	page,
}) => {
	await page.goto('/?case=paginated-project-chapter');
	const initial = await settleChapter(page, true);
	const original = await chapterCapture(page);
	const title = page.locator(chapterPages).first().getByRole('heading', { name: 'First chapter' });
	await title.click({ position: { x: 200, y: 8 } });
	await page.keyboard.insertText(' edited');
	await expect(page.locator(chapterPages).first().getByRole('heading')).toHaveText(
		'First chapter edited',
	);
	await probeButton(page, 'Change document page width').click();
	const reflowed = await settleChapter(page, true);
	expect(reflowed.pages).toBeGreaterThan(initial.pages);
	await probeButton(page, 'Undo chapter edit').click();
	const undone = await settleChapter(page, true);
	expect(undone.undoDepth).toBe(initial.undoDepth);
	expectExtraParagraphs(await chapterCapture(page), original);
});

test('window size changes the pagination work ahead of the viewport, not the settled pages', async ({
	page,
}) => {
	async function openLongChapter(width: number, height: number): Promise<ChapterPagination> {
		await page.setViewportSize({ width, height });
		await page.goto('/?case=paginated-project-chapter');
		await page.addStyleTag({
			content: '[data-testid="project-page-viewport"] { max-height: 40vh; }',
		});
		await probeButton(page, 'Open long project chapter').click();
		await expect(page.locator(chapterPages).first()).toHaveCSS('width', '500px');
		return settleChapter(page);
	}

	const narrowWindow = await openLongChapter(400, 440);
	expect(narrowWindow.viewedPage).toBe(0);
	expect(narrowWindow.paginatedTo).toBeLessThan(narrowWindow.pages);
	await page.setViewportSize({ width: 900, height: 440 });
	await expect(page.locator(chapterPages).first()).toHaveCSS('width', '500px');
	const widerWindow = await settleChapter(page);
	expect(widerWindow.document).toEqual(narrowWindow.document);
	expect(widerWindow.paginatedTo).toBe(narrowWindow.paginatedTo);
	const firstResult = await settleChapter(page, true);

	const wideWindow = await openLongChapter(1100, 1100);
	expect(wideWindow.paginatedTo).toBeGreaterThan(narrowWindow.paginatedTo);
	const secondResult = await settleChapter(page, true);
	expect(secondResult.document).toEqual(firstResult.document);
	expect(secondResult.pageWidth).toBe(firstResult.pageWidth);
	expect(secondResult.pages).toBe(firstResult.pages);
});

test('restoring the original page width before Undo does not restore the authored structure', async ({
	page,
}) => {
	await page.goto('/?case=paginated-project-chapter');
	const initial = await settleChapter(page, true);
	const authored = await chapterCapture(page);
	const title = page.locator(chapterPages).first().getByRole('heading', { name: 'First chapter' });
	await title.click({ position: { x: 200, y: 8 } });
	await page.keyboard.insertText(' edited');
	const edited = await settleChapter(page, true);
	expect(edited.undoDepth).toBe(initial.undoDepth + 1);

	await probeButton(page, 'Change document page width').click();
	const narrowed = await settleChapter(page, true);
	expect(narrowed.pageWidth).toBeLessThan(edited.pageWidth);
	expect(narrowed.pages).toBeGreaterThan(edited.pages);
	expect(narrowed.undoDepth).toBe(edited.undoDepth);

	await probeButton(page, 'Change document page width').click();
	const restored = await settleChapter(page, true);
	expect(restored.pageWidth).toBe(edited.pageWidth);
	const insertedBlank = restored.reflowChanges?.find(
		({ before, after }) => after.blank > before.blank,
	);
	expect(insertedBlank?.type).toBe('PAGE_LAYOUT_REUNITE_PEERS');
	const authoredEdit = structuredClone(authored);
	authoredEdit.content[0].content[0].text = 'First chapter edited';
	expectExtraParagraphs(await chapterCapture(page), authoredEdit);

	await probeButton(page, 'Undo chapter edit').click();
	const undone = await settleChapter(page, true);
	expect(undone.undoDepth).toBe(initial.undoDepth);
	expectExtraParagraphs(await chapterCapture(page), authored);
});

test('the project chapter format cannot represent paragraph alignment from the original editor', async ({
	page,
}) => {
	await page.goto('/?case=paginated-project-chapter');
	await probeButton(page, 'Open second chapter').click();
	await settleChapter(page);
	await probeButton(page, 'Center paragraph').click();
	await expect(page.locator(chapterPages).locator('p')).toHaveCSS('text-align', 'center');
	await probeButton(page, 'Capture candidate').click();
	await expect(page.getByRole('alert')).toHaveText(
		'The current project format cannot represent all of this formatting.',
	);
	await expect(page.getByTestId('project-page-capture')).toBeEmpty();
	await expect(page.locator(chapterPages).locator('p')).toHaveText('A different chapter.');
});

test('an unmarked heading split still makes a page snapshot ambiguous in the original editor', async ({
	page,
}) => {
	await page.goto('/?case=paginated-project-chapter');
	await probeButton(page, 'Change document page width').click();
	await probeButton(page, 'Open long heading chapter').click();
	const { pages } = await settleChapter(page);
	expect(pages).toBeGreaterThan(1);
	const source = page.getByTestId('project-page-source');
	const authored = JSON.parse((await source.textContent())!);
	const projected = await chapterCapture(page);
	expect(authored.content).toHaveLength(1);
	expect(projected.content.length).toBeGreaterThan(1);
	expect(projected.content.every(({ type }: { type: string }) => type === 'heading')).toBe(true);
});

test('provenance in the original paginator preserves the project chapter after reflow, Undo and Redo', async ({
	page,
}) => {
	await page.goto('/?case=paginated-project-chapter&markers=1');
	const source = page.getByTestId('project-page-source');
	await expect(source).not.toHaveText('');
	const original = JSON.parse((await source.textContent())!);
	const initial = await settleChapter(page, true);
	expect(await chapterCapture(page)).toEqual(original);

	const title = page.locator(chapterPages).first().getByRole('heading', { name: 'First chapter' });
	await title.click({ position: { x: 200, y: 8 } });
	await page.keyboard.insertText(' edited');
	const edited = structuredClone(original);
	edited.content[0].content[0].text = 'First chapter edited';

	await probeButton(page, 'Change document page width').click();
	const narrowed = await settleChapter(page, true);
	expect(narrowed.pages).toBeGreaterThan(initial.pages);
	expect(narrowed.markers?.splits).toBeGreaterThan(0);
	expect(await chapterCapture(page)).toEqual(edited);
	await probeButton(page, 'Change document page width').click();
	const restored = await settleChapter(page, true);
	expect(restored.markers?.blanks).toBeGreaterThan(0);
	expect(restored.markers?.reunions).toBeGreaterThan(0);
	expect(await chapterCapture(page)).toEqual(edited);

	await probeButton(page, 'Undo chapter edit').click();
	await settleChapter(page, true);
	expect(await chapterCapture(page)).toEqual(original);
	await probeButton(page, 'Redo chapter edit').click();
	await settleChapter(page, true);
	expect(await chapterCapture(page)).toEqual(edited);
	await probeButton(page, 'Open first chapter').click();
	await settleChapter(page, true);
	await expect(page.locator(chapterPages).first().locator('.prosemirror-page-end')).toHaveCount(1);
	expect(await chapterCapture(page)).toEqual(edited);
});

test('a marked heading split round-trips, but a replacement across its boundary is not safe to capture', async ({
	page,
}) => {
	await page.goto('/?case=paginated-project-chapter&markers=1');
	await probeButton(page, 'Change document page width').click();
	await probeButton(page, 'Open long heading chapter').click();
	const layout = await settleChapter(page, true);
	expect(layout.pages).toBeGreaterThan(1);
	expect(layout.markers?.splits).toBeGreaterThan(0);
	const original = JSON.parse((await page.getByTestId('project-page-source').textContent())!);
	expect(await chapterCapture(page)).toEqual(original);

	await probeButton(page, 'Select across marked boundary').click();
	await page.keyboard.insertText('X');
	await expect(page.locator('.viewport .ProseMirror')).toContainText('X');
	await probeButton(page, 'Capture candidate').click();
	await expect(page.getByRole('alert')).toContainText('layout token');
	await expect(page.getByTestId('project-page-capture')).toBeEmpty();
	await expect(page.locator('.viewport .ProseMirror')).toContainText('X');

	await probeButton(page, 'Undo chapter edit').click();
	await settleChapter(page, true);
	expect(await chapterCapture(page)).toEqual(original);
});

test('a heading replacement consumes the crossed marker in the real editor and survives reflow, Undo and Redo', async ({
	page,
}) => {
	await page.goto('/?case=paginated-project-chapter&markers=1&repair=1');
	await probeButton(page, 'Change document page width').click();
	await probeButton(page, 'Open long heading chapter').click();
	const layout = await settleChapter(page, true);
	expect(layout.markers?.splits).toBeGreaterThan(1);
	const authored = await chapterCapture(page);
	const first = page.locator(chapterPages).getByRole('heading').first();
	const split = (await first.textContent())!.length;
	const edited = structuredClone(authored);
	const originalText = authored.content[0].content[0].text;
	edited.content[0].content[0].text = `${originalText.slice(0, split - 1)}X${originalText.slice(split + 1)}`;

	await probeButton(page, 'Select across marked boundary').click();
	await page.keyboard.insertText('X');
	const changed = await settleChapter(page, true);
	expect(changed.undoDepth).toBe(1);
	expect(await chapterCapture(page)).toEqual(edited);
	await probeButton(page, 'Reflow marked pages').click();
	await settleChapter(page, true);
	expect(await chapterCapture(page)).toEqual(edited);
	await probeButton(page, 'Undo chapter edit').click();
	const undone = await settleChapter(page, true);
	expect(undone.undoDepth).toBe(0);
	expect(await chapterCapture(page)).toEqual(authored);
	await probeButton(page, 'Redo chapter edit').click();
	const redone = await settleChapter(page, true);
	expect(redone.undoDepth).toBe(1);
	expect(await chapterCapture(page)).toEqual(edited);
});
