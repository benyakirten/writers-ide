import { expect, type Locator, type Page } from '@playwright/test';

export async function useOffscreenPageRendering(page: Page): Promise<void> {
	await page.addStyleTag({
		content: '[aria-label="Paged chapter"] > .prosemirror-page { content-visibility: auto; }',
	});
}

// A DOM selection can be correct before the browser has delivered selectionchange
// to the editor. Wait for that event, not a timeout or a private EditorView API.
export async function selectWithKeyboard(page: Page, text: string) {
	await Promise.all([
		page.evaluate(
			(expected) =>
				new Promise<void>((resolve) => {
					const changed = () => {
						if (window.getSelection()?.toString() === expected) {
							document.removeEventListener('selectionchange', changed);
							queueMicrotask(resolve);
						}
					};
					document.addEventListener('selectionchange', changed);
				}),
			text,
		),
		(async () => {
			for (let index = 0; index < text.length; index++) {
				await page.keyboard.press('Shift+ArrowLeft');
			}
		})(),
	]);
	await expect.poll(() => page.evaluate(() => window.getSelection()?.toString())).toBe(text);
}

// Logical text offsets deliberately ignore model-only page/paragraph wrappers.
export async function selectionOffsets(editor: Locator) {
	return editor.evaluate((root) => {
		const selection = window.getSelection()!;
		const offset = (node: Node | null, position: number) => {
			if (!node || !root.contains(node)) {
				return -1;
			}
			const range = document.createRange();
			range.selectNodeContents(root);
			range.setEnd(node, position);
			return range.toString().length;
		};
		return {
			anchor: offset(selection.anchorNode, selection.anchorOffset),
			focus: offset(selection.focusNode, selection.focusOffset),
			collapsed: selection.isCollapsed,
		};
	});
}

export async function selectTextRange(editor: Locator, anchor: number, focus: number) {
	async function setRange() {
		await editor.evaluate(
			async (root, offsets) => {
				const point = (offset: number): [Node, number] => {
					const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
					let node = walker.nextNode();
					while (node) {
						if (offset <= node.textContent!.length) {
							return [node, offset];
						}
						offset -= node.textContent!.length;
						node = walker.nextNode();
					}
					throw new Error('Selection offset is outside the document');
				};
				const start = point(offsets.anchor);
				const end = point(offsets.focus);
				const selection = window.getSelection()!;
				if (
					selection.anchorNode === start[0] &&
					selection.anchorOffset === start[1] &&
					selection.focusNode === end[0] &&
					selection.focusOffset === end[1]
				) {
					return;
				}
				await new Promise<void>((resolve) => {
					document.addEventListener('selectionchange', () => queueMicrotask(resolve), {
						once: true,
					});
					window.getSelection()!.setBaseAndExtent(...start, ...end);
				});
			},
			{ anchor, focus },
		);
	}
	// Reflow can replace endpoint nodes while selectionchange is being delivered.
	// Repeat only selection setup, resolving against the current DOM on each attempt.
	await expect
		.poll(async () => {
			await setRange();
			return selectionOffsets(editor);
		})
		.toEqual({ anchor, focus, collapsed: anchor === focus });
}

export async function placeCaretAtParagraphStart(editor: Locator, paragraph: Locator) {
	let offset = 0;
	await expect
		.poll(async () => {
			offset = await paragraph.evaluate(async (element) => {
				const root = element.closest('.ProseMirror')!;
				const range = document.createRange();
				range.selectNodeContents(root);
				range.setEnd(element, 0);
				const position = range.toString().length;
				const selection = window.getSelection()!;
				if (selection.isCollapsed && element.contains(selection.anchorNode)) {
					// Browsers can represent the same caret with either a paragraph or text node.
					// WebKit need not emit selectionchange when switching between those points.
					range.setStart(element, 0);
					range.setEnd(selection.anchorNode!, selection.anchorOffset);
					if (range.toString().length === 0) {
						return position;
					}
				}
				await new Promise<void>((resolve) => {
					document.addEventListener('selectionchange', () => queueMicrotask(resolve), {
						once: true,
					});
					selection.setBaseAndExtent(element, 0, element, 0);
				});
				return position;
			});
			const selection = await selectionOffsets(editor);
			return selection.collapsed && selection.anchor === offset && selection.focus === offset;
		})
		.toBe(true);
	return offset;
}

export async function replaceDocument(editor: Locator, text: string) {
	// Reacquire only selection setup if startup work displaces focus or the range.
	// Replacement and all subsequent user actions/assertions still run once.
	await expect
		.poll(
			async () => {
				await editor.press('ControlOrMeta+a');
				const currentText = (await editor.textContent())!;
				const selection = await selectionOffsets(editor);
				const focused = await editor.evaluate(
					(root) => root.ownerDocument.activeElement === root && root.ownerDocument.hasFocus(),
				);
				const complete =
					selection.anchor === 0 &&
					selection.focus === currentText.length &&
					(currentText.length === 0 || !selection.collapsed);
				return { focused, complete, length: currentText.length, ...selection };
			},
			{ message: 'Document replacement requires editor focus and a complete in-editor selection' },
		)
		.toMatchObject({ focused: true, complete: true });
	await editor.fill(text);
	await expect(editor).toBeFocused();
	await expect
		.poll(async () => {
			const actual = await editor.textContent();
			return { matches: actual === text, length: actual?.length, prefix: actual?.slice(0, 80) };
		})
		.toMatchObject({ matches: true, length: text.length });
	await expect
		.poll(() => selectionOffsets(editor))
		.toEqual({
			anchor: text.length,
			focus: text.length,
			collapsed: true,
		});
}
