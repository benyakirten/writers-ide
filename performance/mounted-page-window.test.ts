import { expect, test, type Locator, type Page } from '@playwright/test';
import { Schema } from 'prosemirror-model';
import { matchRevisionEndpoint } from '../src/lib/editor/local-project/paged-chapter-endpoints';
import { attachReport, measure } from './manuscript-benchmark-helpers';

const pitch = 516;
const pageCount = 256;

function scrollToPage(viewport: Locator, index: number) {
	return viewport.evaluate((node, scrollTop) => {
		node.scrollTop = scrollTop;
	}, index * pitch);
}

function expectedCopy(first: number, last: number): string {
	const pages = Array.from({ length: last - first }, (_, index) => first + index);
	const paragraphs = pages.flatMap((page) =>
		Array.from(
			{ length: page === 127 ? 53 : 24 },
			(_, index) => `Page ${page + 1}, paragraph ${index + 1}: lighthouse`,
		),
	);
	return [...paragraphs, ''].join('\n\n');
}

test('bounded selection keeps authored endpoints after independently repaginating', async ({
	page,
}, testInfo) => {
	await page.goto('/?case=mounted-page-window&windowed=1&logical=1&remap=1');
	const editor = page.getByRole('textbox', { name: 'Mounted manuscript' });
	await expect(editor).toBeEditable();
	await page.getByRole('button', { name: 'Select authored range' }).click();
	const before = await clipboardEvent(editor, 'copy');
	const endpoint = `Page 128, paragraph 1: ${'lighthouse harbor wall. '.repeat(220)}`.slice(
		0,
		2600,
	);
	const expected = expectedCopy(2, 127) + endpoint;
	expect(before.text).toBe(expected);
	const reports = [];
	for (const [label, height] of [
		['Use shorter pages', 340],
		['Restore page height', 500],
		['Use shorter pages', 340],
	] as const) {
		await page.getByRole('button', { name: label }).click();
		await expect(page.getByRole('alert')).toHaveCount(0);
		const report = await page
			.getByTestId('remap-report')
			.evaluate((node) => JSON.parse(node.textContent!));
		expect(report).toMatchObject({ height, backward: true, anchorPage: 128 });
		await expect(editor.locator(':scope > .prosemirror-page')).toHaveCount(7);
		await expect(editor.locator('p[data-peer="true"]')).toBeInViewport();
		const copied = await clipboardEvent(editor, 'copy');
		expect(copied).toEqual(before);
		reports.push(report);
	}
	expect(reports[0].fragmentOffset).toBeGreaterThan(reports[1].fragmentOffset);
	expect(reports[2].fragmentOffset).toBe(reports[0].fragmentOffset);
	const cut = await clipboardEvent(editor, 'cut');
	expect(cut).toEqual(before);
	await expect(page.getByTestId('current-fixture-revision')).toHaveText('Cut');
	const edit = await page
		.getByTestId('edit-report')
		.evaluate((node) => JSON.parse(node.textContent!));
	expect(edit).toMatchObject({ kind: 'Cut', chapters: 17, survivor: '1' });
	await page.getByRole('button', { name: 'Visit Original' }).click();
	await expect(page.getByTestId('current-fixture-revision')).toHaveText('Original');
	expect(await clipboardEvent(editor, 'copy')).toEqual(before);
	await attachReport(testInfo, {
		copiedCharacters: expected.length,
		reports,
		cutVerifyMs: edit.verifyMs,
	});
});

type Mode = 'full' | 'window' | 'logical';

async function openWindow(page: Page, mode: Mode) {
	await page.goto(
		`/?case=mounted-page-window&windowed=${mode === 'full' ? 0 : 1}&logical=${mode === 'logical' ? 1 : 0}`,
	);
	const editor = page.getByRole('textbox', { name: 'Mounted manuscript' });
	const viewport = page.getByTestId('mounted-manuscript-viewport');
	const renderedPages = editor.locator(':scope > .prosemirror-page');
	const opening = (index: number) =>
		editor.getByText(`Page ${index + 1}, paragraph 1: lighthouse`, { exact: true });
	await expect(opening(0)).toBeInViewport();
	return { editor, viewport, renderedPages, opening };
}

async function extendRange(
	page: Page,
	fixture: Awaited<ReturnType<typeof openWindow>>,
	mode: Mode,
	first: number,
	last: number,
) {
	const { viewport, opening } = fixture;
	await scrollToPage(viewport, first);
	await expect(opening(first)).toBeInViewport();
	await opening(first).click({ position: { x: 1, y: 8 } });
	await scrollToPage(viewport, last);
	await expect(opening(last)).toBeInViewport();
	if (mode !== 'full') {
		await expect(opening(first)).toHaveCount(0);
	}
	return measure(page, 'Extend selection to an earlier page', async () => {
		await opening(last).click({ position: { x: 1, y: 8 }, modifiers: ['Shift'] });
		if (mode === 'logical') {
			await expect(opening(first)).toHaveCount(0);
		} else {
			await expect(opening(first)).toBeAttached();
		}
	});
}

function clipboardEvent(editor: Locator, kind: 'copy' | 'cut' | 'paste', html?: string) {
	return editor.evaluate(
		(node, { kind, html }) => {
			const clipboardData = new DataTransfer();
			if (html !== undefined) {
				clipboardData.setData('text/html', html);
			}
			node.dispatchEvent(
				new ClipboardEvent(kind, { clipboardData, bubbles: true, cancelable: true }),
			);
			return {
				text: clipboardData.getData('text/plain'),
				html: clipboardData.getData('text/html'),
			};
		},
		{ kind, html },
	);
}

test('revision endpoint matching refuses duplicates and changed blocks', () => {
	const schema = new Schema({
		nodes: { doc: { content: 'paragraph+' }, paragraph: { content: 'text*' }, text: {} },
	});
	const chapter = (...paragraphs: string[]) =>
		new Map([
			[
				'chapter',
				schema.node(
					'doc',
					null,
					paragraphs.map((value) => schema.node('paragraph', null, schema.text(value))),
				),
			],
		]);
	const endpoint = { chapter: 'chapter', block: 0, offset: 2, affinity: 'after' } as const;
	const before = chapter('Original', 'Other');
	expect(matchRevisionEndpoint(endpoint, before, chapter('Other', 'Original'))).toEqual({
		...endpoint,
		block: 1,
	});
	expect(
		matchRevisionEndpoint(endpoint, before, chapter('Other', 'Original', 'Original')),
	).toBeUndefined();
	expect(
		matchRevisionEndpoint(endpoint, chapter('Original', 'Original'), chapter('Other', 'Original')),
	).toBeUndefined();
	expect(
		matchRevisionEndpoint(endpoint, before, chapter('Original edited', 'Other')),
	).toBeUndefined();
	expect(
		matchRevisionEndpoint(
			endpoint,
			chapter('Original', 'Original'),
			chapter('Original', 'Original'),
		),
	).toEqual(endpoint);
});

test('carrying a selection to another revision preserves matches or reveals a fallback caret', async ({
	page,
}) => {
	const fixture = await openWindow(page, 'logical');
	const { editor, opening, viewport, renderedPages } = fixture;
	const carry = async (name: string, kind: 'preserved' | 'fallback', chapter: string) => {
		await page.getByRole('button', { name: `Carry selection to ${name}`, exact: true }).click();
		await expect(page.getByTestId('current-fixture-revision')).toHaveText(name);
		await expect(page.getByTestId('carried-selection')).toHaveText(
			JSON.stringify({ kind, chapter }),
		);
		await expect(editor).toBeFocused();
	};
	await extendRange(page, fixture, 'logical', 2, 36);
	await clipboardEvent(editor, 'cut');
	await expect(page.getByTestId('current-fixture-revision')).toHaveText('Cut');
	const original = page.getByRole('button', { name: 'Visit Original', exact: true });
	await original.click();
	await extendRange(page, fixture, 'logical', 42, 56);
	await carry('Cut', 'preserved', '8');
	await expect(opening(56)).toBeInViewport();
	await expect(renderedPages).toHaveCount(7);
	expect((await clipboardEvent(editor, 'copy')).text).toBe(expectedCopy(42, 56));

	await original.click();
	await scrollToPage(viewport, 0);
	await expect(opening(0)).toBeInViewport();
	await opening(0).click({ position: { x: 1, y: 8 } });
	await opening(1).click({ position: { x: 1, y: 8 }, modifiers: ['Shift'] });
	await carry('Cut', 'preserved', '1');
	expect((await clipboardEvent(editor, 'copy')).text).toBe(expectedCopy(0, 1));

	await original.click();
	await carry('Cut', 'fallback', '1');
	await expect(opening(0)).toBeInViewport();
	const selection = await editor.evaluate((node) => {
		const selected = node.ownerDocument.getSelection();
		return {
			collapsed: selected?.isCollapsed,
			text: selected?.anchorNode?.parentElement?.closest('p')?.textContent,
		};
	});
	expect(selection).toEqual({ collapsed: true, text: 'Page 1, paragraph 1: lighthouse' });
});

for (const mode of ['full', 'window', 'logical'] as const) {
	const windowed = mode !== 'full';
	test(`${mode} mounted page projection`, async ({ page }, testInfo) => {
		const fixture = await openWindow(page, mode);
		const { editor, viewport, renderedPages, opening } = fixture;
		await scrollToPage(viewport, 127);
		await expect(opening(127)).toBeInViewport();
		const mountedBefore = await renderedPages.count();
		expect(mountedBefore).toBe(windowed ? 7 : pageCount);
		const button = page.getByRole('button', { name: 'Split overflowing page' });
		const splitTiming = await measure(page, 'Split one overflowing page', () => button.click());
		const split = await page
			.getByTestId('split-report')
			.evaluate((node) => JSON.parse(node.textContent!));
		expect(split).toMatchObject({
			authoredUnchanged: true,
			pagesBefore: mountedBefore,
			paragraphsBefore: 53,
		});
		expect(split.paragraphsAfter).toBeLessThan(split.paragraphsBefore);
		expect(split.pagesAfter).toBe(mountedBefore + 1);
		await expect(opening(127)).toBeInViewport();
		const caret = await editor.evaluate((root) => {
			const selection = root.ownerDocument.getSelection();
			return {
				collapsed: selection?.isCollapsed,
				paragraph: selection?.anchorNode?.parentElement?.closest('p')?.textContent,
			};
		});
		expect(caret).toEqual({ collapsed: true, paragraph: 'Page 128, paragraph 53: lighthouse' });

		const first = 2;
		const last = 36;
		const selectionTiming = await extendRange(page, fixture, mode, first, last);
		const copied = await clipboardEvent(editor, 'copy');
		expect(copied.text).toBe(expectedCopy(first, last));
		expect(copied.html).toContain('<em>lighthouse</em>');
		expect(copied.html).not.toContain('prosemirror-page');
		await expect(opening(last)).toBeInViewport();
		const mountedDuringSelection = await renderedPages.count();
		if (mode === 'logical') {
			expect(mountedDuringSelection).toBe(mountedBefore);
		} else if (windowed) {
			expect(mountedDuringSelection).toBeGreaterThan(mountedBefore);
			expect(mountedDuringSelection).toBeLessThan(pageCount);
			await opening(last).click({ position: { x: 1, y: 8 } });
			await expect(renderedPages).toHaveCount(mountedBefore);
			await expect(opening(first)).toHaveCount(0);
		}
		await attachReport(testInfo, {
			mode,
			split,
			splitTiming,
			selectionTiming,
			mountedBefore,
			mountedDuringSelection,
			copiedCharacters: copied.text.length,
		});
		console.table([
			{ mode, ...split, mountedDuringSelection, copiedCharacters: copied.text.length },
		]);
	});

	for (const last of mode === 'logical' ? [36, 96, 224] : [36]) {
		test(`${mode} wide edits and alternate snapshot visits through page ${last + 1}`, async ({
			page,
		}, testInfo) => {
			const fixture = await openWindow(page, mode);
			const { editor } = fixture;
			const current = page.getByTestId('current-fixture-revision');
			const status = page.getByTestId('edit-report');
			const visit = async (name: string) => {
				await page.getByRole('button', { name: `Visit ${name}`, exact: true }).click();
				await expect(current).toHaveText(name);
			};
			const readEdit = () => status.evaluate((node) => JSON.parse(node.textContent!));
			const first = 2;
			const retiredChapters = Math.floor(last / 8);
			const originalCopy = expectedCopy(first, last);
			await extendRange(page, fixture, mode, first, last);
			const cut = await clipboardEvent(editor, 'cut');
			expect(cut.text).toBe(originalCopy);
			expect(cut.html).toContain('<em>lighthouse</em>');
			await expect(current).toHaveText('Cut');
			const cutReport = await readEdit();
			expect(cutReport).toMatchObject({
				kind: 'Cut',
				chapters: 32 - retiredChapters,
				survivor: '1',
			});
			const prefix = expectedCopy(0, first).trimEnd().split('\n\n');
			const suffix = expectedCopy(last, (retiredChapters + 1) * 8)
				.trimEnd()
				.split('\n\n');
			const paragraphText = (report: { body: { content: { content: { text: string }[] }[] } }) =>
				report.body.content.map((paragraph) => paragraph.content.map(({ text }) => text).join(''));
			expect(paragraphText(cutReport)).toEqual([...prefix, ...suffix]);

			await visit('Original');
			expect((await clipboardEvent(editor, 'copy')).text).toBe(originalCopy);
			await expect(editor).toBeFocused();
			await expect
				.poll(() =>
					editor.evaluate((element) => ({
						collapsed: element.ownerDocument.getSelection()?.isCollapsed,
						inside: element.contains(element.ownerDocument.getSelection()?.anchorNode ?? null),
					})),
				)
				.toEqual({ collapsed: false, inside: true });
			await page.keyboard.press('x');
			await expect(current).toHaveText('Replace');
			const replaceReport = await readEdit();
			expect(paragraphText(replaceReport)).toEqual([
				...prefix,
				`x${suffix[0]}`,
				...suffix.slice(1),
			]);

			await visit('Original');
			await clipboardEvent(
				editor,
				'paste',
				'<p><strong>Bold insert</strong></p><p><em>Italic insert:</em></p>',
			);
			await expect(current).toHaveText('Paste');
			const pasteReport = await readEdit();
			expect(paragraphText(pasteReport)).toEqual([
				...prefix,
				'Bold insert',
				`Italic insert:${suffix[0]}`,
				...suffix.slice(1),
			]);
			await expect(
				editor.locator('strong').getByText('Bold insert', { exact: true }),
			).toBeAttached();
			await expect(
				editor.locator('em').getByText('Italic insert:', { exact: true }),
			).toBeAttached();

			const cutOpening = editor.getByText(suffix[0], { exact: true });
			const replacedOpening = editor.getByText(`x${suffix[0]}`, { exact: true });
			const pastedOpening = editor.getByText(`Italic insert:${suffix[0]}`, { exact: true });
			await visit('Cut');
			await expect(cutOpening).toBeInViewport();
			await visit('Replace');
			await expect(replacedOpening).toBeInViewport();
			await visit('Paste');
			await expect(pastedOpening).toBeInViewport();
			await visit('Original');
			expect((await clipboardEvent(editor, 'copy')).text).toBe(originalCopy);
			await expect(page.getByRole('alert')).toHaveCount(0);
			await attachReport(testInfo, {
				mode,
				last,
				selectedCharacters: originalCopy.length,
				editTimings: [cutReport, replaceReport, pasteReport].map(
					({ kind, verifyMs, mountMs, clipboard, editMs }) => ({
						kind,
						verifyMs,
						mountMs,
						clipboard,
						editMs,
					}),
				),
			});
		});
	}

	if (windowed) {
		test(`${mode} drag selection continues after scrolling past its anchor`, async ({ page }) => {
			const fixture = await openWindow(page, mode);
			const first = 2;
			const last = 12;
			await scrollToPage(fixture.viewport, first);
			await expect(fixture.opening(first)).toBeInViewport();
			const start = await fixture.opening(first).boundingBox();
			expect(start).not.toBeNull();
			await page.mouse.move(start!.x + 1, start!.y + 8);
			await page.mouse.down();
			try {
				await scrollToPage(fixture.viewport, last);
				await expect(fixture.opening(last)).toBeInViewport();
				await expect(fixture.opening(first)).toHaveCount(0);
				const end = await fixture.opening(last).boundingBox();
				expect(end).not.toBeNull();
				await page.mouse.move(end!.x + 2, end!.y + 9);
				if (mode === 'logical') {
					await expect(fixture.opening(first)).toHaveCount(0);
				} else {
					await expect(fixture.opening(first)).toBeAttached();
				}
			} finally {
				await page.mouse.up();
			}
			expect((await clipboardEvent(fixture.editor, 'copy')).text).toBe(expectedCopy(first, last));
		});
	}

	for (const last of [96, 224]) {
		test(`${mode} selection from page 3 to page ${last + 1}`, async ({ page }, testInfo) => {
			const fixture = await openWindow(page, mode);
			const timing = await extendRange(page, fixture, mode, 2, last);
			const mountedDuringSelection = await fixture.renderedPages.count();
			const selectionUpdateMs = Number(await page.getByTestId('selection-update').textContent());
			const copyStart = performance.now();
			const copied = await clipboardEvent(fixture.editor, 'copy');
			const copyRoundTripMs = performance.now() - copyStart;
			const expected = expectedCopy(2, last);
			expect(copied.text).toBe(expected);
			expect(copied.html).toContain('<em>lighthouse</em>');
			if (mode === 'logical') {
				const middle = Math.floor(last / 2);
				await scrollToPage(fixture.viewport, middle);
				await expect(fixture.opening(middle)).toBeInViewport();
				await expect(fixture.opening(2)).toHaveCount(0);
				await expect(fixture.opening(last)).toHaveCount(0);
				const visibleSelection = await fixture.editor.evaluate((element) =>
					element.ownerDocument.getSelection()?.toString(),
				);
				expect(visibleSelection).toContain(`Page ${middle + 1}, paragraph 1: lighthouse`);
				expect((await clipboardEvent(fixture.editor, 'copy')).text).toBe(expected);
				await scrollToPage(fixture.viewport, last);
				await expect(fixture.opening(last)).toBeInViewport();
			}
			if (windowed) {
				expect(mountedDuringSelection).toBe(mode === 'logical' ? 7 : last + 3);
				await fixture.opening(last).click({ position: { x: 1, y: 8 } });
				await expect(fixture.renderedPages).toHaveCount(7);
			}
			await attachReport(testInfo, {
				mode,
				last,
				timing,
				selectionUpdateMs,
				copyRoundTripMs,
				mountedDuringSelection,
				copiedCharacters: copied.text.length,
			});
		});
	}
}
