import { expect } from '@playwright/test';
import { expectVisiblePagesToFit, test } from './fixtures/smoke';
import {
	placeCaretAtParagraphStart,
	replaceDocument,
	selectionOffsets,
	selectTextRange,
} from './fixtures/pagination-selection';

const prose = 'The patient writer follows the words across the turning page. ';

for (const after of ['After', '']) {
	test(`Backspace outdents ${after ? 'a populated' : 'an empty'} paragraph before joining`, async ({
		page,
		app,
	}) => {
		const { editor, viewport } = app;
		await replaceDocument(editor, 'Before');
		await page.keyboard.press('Enter');
		if (after) {
			await page.keyboard.insertText(after);
		}
		const paragraphs = editor.locator(':scope > .prosemirror-page > p');
		await expect(paragraphs).toHaveCount(2);
		const current = paragraphs.nth(1);
		await expect.poll(() => current.evaluate((element) => element.style.textIndent)).toBe('40px');
		await placeCaretAtParagraphStart(editor, current);
		await page.keyboard.press('Backspace');
		await expect.poll(() => current.evaluate((element) => element.style.textIndent)).toBe('0px');
		await expect(paragraphs).toHaveCount(2);
		await expect.poll(() => editor.textContent()).toBe('Before' + after);
		await expect
			.poll(() => selectionOffsets(editor))
			.toEqual({ anchor: 6, focus: 6, collapsed: true });
		await page.keyboard.press('Backspace');
		await expect(paragraphs).toHaveCount(1);
		await expect.poll(() => editor.textContent()).toBe('Before' + after);
		await expect
			.poll(() => selectionOffsets(editor))
			.toEqual({ anchor: 6, focus: 6, collapsed: true });
		await expectVisiblePagesToFit(viewport);
	});
}

test('Backspace at an automatic continuation deletes one logical character and preserves marks, caret and undo', async ({
	page,
	app,
}) => {
	const { editor, viewport } = app;
	const pages = editor.locator(':scope > .prosemirror-page');
	const text = prose.repeat(70);
	await replaceDocument(editor, text);
	await selectTextRange(editor, 0, text.length);
	await page.keyboard.press('Meta+b');
	await expect.poll(() => pages.count()).toBeGreaterThan(1);
	await pages.first().scrollIntoViewIfNeeded();
	await expectVisiblePagesToFit(viewport);
	const continuation = pages.nth(1).locator(':scope > p').first();
	await expect(continuation).toHaveAttribute('data-peer', 'true');
	const boundary = await placeCaretAtParagraphStart(editor, continuation);
	const expected = text.slice(0, boundary - 1) + text.slice(boundary);
	await page.keyboard.press('Backspace');
	await expect.poll(() => editor.textContent()).toBe(expected);
	await expect
		.poll(() => selectionOffsets(editor))
		.toEqual({ anchor: boundary - 1, focus: boundary - 1, collapsed: true });
	await expect
		.poll(async () => {
			const parts = await editor.locator('strong').allTextContents();
			return parts.join('');
		})
		.toBe(expected);
	await expectVisiblePagesToFit(viewport);
	await page.keyboard.press('Meta+z');
	await expect.poll(() => editor.textContent()).toBe(text);
	await expect
		.poll(() => selectionOffsets(editor))
		.toEqual({ anchor: boundary, focus: boundary, collapsed: true });
	await expect
		.poll(async () => {
			const parts = await editor.locator('strong').allTextContents();
			return parts.join('');
		})
		.toBe(text);
	await page.keyboard.press('Meta+y');
	await expect.poll(() => editor.textContent()).toBe(expected);
	await expect
		.poll(() => selectionOffsets(editor))
		.toEqual({ anchor: boundary - 1, focus: boundary - 1, collapsed: true });
	await page.keyboard.insertText('!');
	await expect
		.poll(() => editor.textContent())
		.toBe(expected.slice(0, boundary - 1) + '!' + expected.slice(boundary - 1));
	await expectVisiblePagesToFit(viewport);
});

test('Backspace removes an explicit page break without deleting the following paragraph', async ({
	page,
	app,
}) => {
	const { editor, viewport } = app;
	const breaks = editor.locator('.prosemirror-page-end');
	const following = breaks.first().locator('xpath=../following-sibling::*[1]/p[1]');
	await following.scrollIntoViewIfNeeded();
	await expectVisiblePagesToFit(viewport);
	const text = await editor.textContent();
	const count = await breaks.count();
	expect(count).toBeGreaterThan(0);
	await following.click();
	const boundary = await placeCaretAtParagraphStart(editor, following);
	const indent = await following.evaluate((element) => parseFloat(element.style.textIndent));
	if (indent > 0) {
		await page.keyboard.press('Backspace');
		await expect.poll(() => following.evaluate((element) => element.style.textIndent)).toBe('0px');
		await expect(breaks).toHaveCount(count);
	}
	await page.keyboard.press('Backspace');
	await expect(breaks).toHaveCount(count - 1);
	await expect.poll(() => editor.textContent()).toBe(text);
	await expect
		.poll(() => selectionOffsets(editor))
		.toEqual({
			anchor: boundary,
			focus: boundary,
			collapsed: true,
		});
	await page.keyboard.press('Meta+z');
	await expect(breaks).toHaveCount(count);
	await expect.poll(() => editor.textContent()).toBe(text);
	await page.keyboard.press('Meta+y');
	await expect(breaks).toHaveCount(count - 1);
	await expect.poll(() => editor.textContent()).toBe(text);
	await expectVisiblePagesToFit(viewport);
});

test('recovers replacement setup when select-all is displaced outside the editor', async ({
	app,
}) => {
	await app.editor.evaluate((root) => {
		if (!(root instanceof HTMLElement)) {
			throw new Error('Expected an HTML editor');
		}
		function displaceSelectAll(event: Event) {
			if (!(event instanceof KeyboardEvent)) {
				return;
			}
			if (event.key.toLowerCase() !== 'a' || !(event.ctrlKey || event.metaKey)) {
				return;
			}
			root.removeEventListener('keydown', displaceSelectAll);
			queueMicrotask(() => {
				root.blur();
				const document = root.ownerDocument;
				const range = document.createRange();
				range.selectNodeContents(document.body);
				const selection = document.getSelection()!;
				selection.removeAllRanges();
				selection.addRange(range);
				root.setAttribute('data-replacement-focus-displaced', 'true');
			});
		}
		root.addEventListener('keydown', displaceSelectAll);
	});
	const text = 'Replacement after displaced select-all.';
	await replaceDocument(app.editor, text);
	await expect(app.editor).toHaveAttribute('data-replacement-focus-displaced', 'true');
	await expect(app.editor).toHaveText(text);
	await expectVisiblePagesToFit(app.viewport);
});

test('replaces the complete document after focus and browser selection are cleared', async ({
	page,
	app,
}) => {
	const { editor, viewport } = app;
	const launcher = page.getByRole('button', { name: 'Settings', exact: true });
	async function prepareReplacement() {
		await editor.evaluate(async (root) => {
			const document = root.ownerDocument;
			const selection = document.getSelection()!;
			if (selection.rangeCount === 0) {
				return;
			}
			await new Promise<void>((resolve) => {
				document.addEventListener('selectionchange', () => queueMicrotask(resolve), {
					once: true,
				});
				selection.removeAllRanges();
			});
		});
		await launcher.focus();
		return launcher.evaluate((button) => ({
			focused: button.ownerDocument.activeElement === button && button.ownerDocument.hasFocus(),
			ranges: button.ownerDocument.getSelection()!.rangeCount,
		}));
	}
	for (const text of [prose.repeat(100), 'Replacement regression: ']) {
		// Repeat only precondition setup if pending editor work changes focus or selection.
		await expect.poll(prepareReplacement).toEqual({ focused: true, ranges: 0 });
		await expect(launcher).toBeFocused();
		await replaceDocument(editor, text);
		await expect(editor).toBeFocused();
		await expect
			.poll(() => selectionOffsets(editor))
			.toEqual({
				anchor: text.length,
				focus: text.length,
				collapsed: true,
			});
		await expectVisiblePagesToFit(viewport);
	}
	await expect(editor.locator(':scope > .prosemirror-page')).toHaveCount(1);
});

test('keeps the typing caret at the logical insertion point when overflow creates pages', async ({
	page,
	app,
}) => {
	const { editor, viewport } = app;
	const pages = editor.locator(':scope > .prosemirror-page');
	const opening = 'Caret regression: ';
	await replaceDocument(editor, opening);
	await expect(pages).toHaveCount(1);
	await expectVisiblePagesToFit(viewport);

	const text = opening + prose.repeat(100);
	await page.keyboard.insertText(prose.repeat(100));
	await expect.poll(() => pages.count()).toBeGreaterThan(1);
	await expectVisiblePagesToFit(viewport);
	await expect
		.poll(() => selectionOffsets(editor))
		.toEqual({
			anchor: text.length,
			focus: text.length,
			collapsed: true,
		});
	await expect
		.poll(() =>
			editor.evaluate(() =>
				Number(
					window
						.getSelection()!
						.focusNode!.parentElement!.closest('.prosemirror-page')!
						.getAttribute('data-index'),
				),
			),
		)
		.toBeGreaterThan(0);

	// Further real keystrokes must append here, not at a remapped page boundary.
	const suffix = 'Still at the caret.';
	await page.keyboard.type(suffix);
	await expect.poll(() => editor.textContent()).toBe(text + suffix);
	await expectVisiblePagesToFit(viewport);
	await selectTextRange(editor, text.length + suffix.length, text.length);
	await expect
		.poll(() => selectionOffsets(editor))
		.toEqual({
			anchor: text.length + suffix.length,
			focus: text.length,
			collapsed: false,
		});
	await page.keyboard.press('Meta+b');
	await expect(editor.locator('strong')).toHaveText(suffix);
	await expect.poll(() => editor.textContent()).toBe(text + suffix);
});

for (const direction of ['forward', 'reverse'] as const) {
	test(`preserves a nonempty ${direction} range and all text through formatting reflow and undo`, async ({
		page,
		app,
	}) => {
		const { editor, viewport } = app;
		const pages = editor.locator(':scope > .prosemirror-page');
		const text = prose.repeat(70);
		// Font weight alone may leave line breaks unchanged. Make the mark widen text
		// in this test so the real paginator has to move the boundary.
		await page.addStyleTag({
			content: '.document-viewport .ProseMirror strong { letter-spacing: 0.25em; }',
		});
		await replaceDocument(editor, text);
		await expect(editor.locator('strong')).toHaveCount(0);
		await expect.poll(() => pages.count()).toBeGreaterThan(1);
		// Replacing content leaves the caret near the end; fitting only visible pages
		// does not establish that the offscreen first page has finished pagination.
		await pages.first().scrollIntoViewIfNeeded();
		await expectVisiblePagesToFit(viewport);
		const initialBoundary = (await pages.first().textContent())!.length;
		const from = 12;
		const to = text.length - 12;
		const anchor = direction === 'forward' ? from : to;
		const focus = direction === 'forward' ? to : from;
		const selection = { anchor, focus, collapsed: false };
		await selectTextRange(editor, anchor, focus);

		await page.keyboard.press('Meta+b');
		await expect
			.poll(async () => (await pages.first().textContent())!.length)
			.toBeLessThan(initialBoundary);
		await expectVisiblePagesToFit(viewport);
		await expect.poll(() => selectionOffsets(editor)).toEqual(selection);
		await expect.poll(() => editor.textContent()).toBe(text);
		await expect
			.poll(() =>
				editor
					.locator('strong')
					.allTextContents()
					.then((parts) => parts.join('')),
			)
			.toBe(text.slice(from, to));

		// Undo removes the user mark, while pagination's reunion/split is not history.
		await page.keyboard.press('Meta+z');
		await expect(editor.locator('strong')).toHaveCount(0);
		await expect
			.poll(async () => (await pages.first().textContent())!.length)
			.toBe(initialBoundary);
		await expectVisiblePagesToFit(viewport);
		await expect.poll(() => selectionOffsets(editor)).toEqual(selection);
		await expect.poll(() => editor.textContent()).toBe(text);
	});
}
