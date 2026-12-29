import { expect, test, type Locator, type Page } from '@playwright/test';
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

	test(`${mode} wide edits and alternate snapshot visits`, async ({ page }, testInfo) => {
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
		const last = 36;
		const originalCopy = expectedCopy(first, last);
		await extendRange(page, fixture, mode, first, last);
		const cut = await clipboardEvent(editor, 'cut');
		expect(cut.text).toBe(originalCopy);
		expect(cut.html).toContain('<em>lighthouse</em>');
		await expect(current).toHaveText('Cut');
		const cutReport = await readEdit();
		expect(cutReport).toMatchObject({ kind: 'Cut', chapters: 28, survivor: '1' });
		const prefix = expectedCopy(0, first).trimEnd().split('\n\n');
		const suffix = expectedCopy(last, 40).trimEnd().split('\n\n');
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
		expect(paragraphText(replaceReport)).toEqual([...prefix, `x${suffix[0]}`, ...suffix.slice(1)]);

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
		await expect(editor.locator('strong').getByText('Bold insert', { exact: true })).toBeAttached();
		await expect(editor.locator('em').getByText('Italic insert:', { exact: true })).toBeAttached();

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
			editTimings: [cutReport, replaceReport, pasteReport].map(({ kind, verifyMs, mountMs }) => ({
				kind,
				verifyMs,
				mountMs,
			})),
		});
	});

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
