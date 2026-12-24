import { expect, test, type Page } from '@playwright/test';
import type { AuthoredSelection } from './fixtures/word-processing/authored-project-history';

type Snapshot = {
	candidate: 'marked' | 'authored';
	input: 'text' | 'paste';
	phase: string;
	before: string;
	after: string;
	snapshot: { content: string | null; error: string | null };
	displayed: { content: string | null; error: string | null };
	editError: string | null;
	inputSelection: { model: AuthoredSelection; browser: AuthoredSelection | null } | null;
	pastedSlice: { openStart: number; openEnd: number; content: unknown[] } | null;
	layoutError: string | null;
	layoutTransactions: number;
	visibleText: string;
	selectedText: string;
	selectedReferenceText: string;
	selectionReversed: boolean;
	selectedPages: [number, number];
	pages: number;
	width: number;
	overflowing: number;
	undo: number;
	redo: number;
};

async function inspect(page: Page): Promise<Snapshot> {
	const output = page.getByTestId('authored-save-source-result');
	await expect(output).not.toHaveText('');
	return JSON.parse((await output.textContent()) ?? '');
}

async function action(page: Page, name: string): Promise<Snapshot> {
	await page.getByRole('button', { name, exact: true }).click();
	return inspect(page);
}

async function dragAcrossPages(page: Page, reversed: boolean): Promise<void> {
	const endpoints = await page.evaluate(() => {
		const selection = window.getSelection();
		if (!selection || selection.rangeCount !== 1 || selection.isCollapsed) {
			throw new Error('Expected the fixture reference range');
		}
		const range = selection.getRangeAt(0);
		function measureEndpoint(start: boolean): { x: number; y: number } {
			const caret = range.cloneRange();
			caret.collapse(start);
			const rect = caret.getBoundingClientRect();
			if (!rect.height || rect.top < 0 || rect.bottom > window.innerHeight) {
				throw new Error('Expected a visible reference endpoint');
			}
			return { x: rect.left, y: rect.top + rect.height / 2 };
		}
		return { start: measureEndpoint(true), end: measureEndpoint(false) };
	});
	const { start, end } = endpoints;
	const anchor = reversed ? end : start;
	const head = reversed ? start : end;
	await page.mouse.click(anchor.x, anchor.y);
	await expect.poll(() => page.evaluate(() => window.getSelection()?.isCollapsed)).toBe(true);
	await page.mouse.down();
	await page.mouse.move(head.x, head.y, { steps: 20 });
	await page.mouse.up();
}

async function extendSelectionAcrossPages(page: Page, reversed: boolean): Promise<void> {
	const reference = await page.evaluate((backward) => {
		const selection = window.getSelection();
		if (!selection || selection.isCollapsed) {
			throw new Error('Expected the fixture reference range');
		}
		const text = selection.toString();
		if (backward) {
			selection.collapseToEnd();
		} else {
			selection.collapseToStart();
		}
		return text;
	}, reversed);
	await expect.poll(() => page.evaluate(() => window.getSelection()?.isCollapsed)).toBe(true);
	const key = reversed ? 'Shift+ArrowLeft' : 'Shift+ArrowRight';
	const maxSteps = reference.length + 20;
	let selected: string | undefined;
	for (let step = 0; step < maxSteps; step++) {
		await page.keyboard.press(key);
		selected = await page.evaluate(() => window.getSelection()?.toString());
		if (selected === reference) {
			break;
		}
	}
	expect(selected, `${key} should reach the prepared range without setting its end`).toBe(
		reference,
	);
}

async function pasteRichText(page: Page): Promise<void> {
	const editor = page.locator('.ProseMirror[contenteditable="true"]');
	const prevented = await editor.evaluate((element) => {
		const data = new DataTransfer();
		data.setData(
			'text/html',
			'<p style="text-align:left"><strong>Harbor order</strong> stays.</p><p style="text-align:left"><em>Keep the map</em> nearby.</p>',
		);
		data.setData('text/plain', 'Plain-text fallback should not be used.');
		const event = new ClipboardEvent('paste', {
			clipboardData: data,
			bubbles: true,
			cancelable: true,
		});
		element.dispatchEvent(event);
		return event.defaultPrevented;
	});
	expect(prevented).toBe(true);
}

async function runComparison(page: Page, button: string, input: Snapshot['input'] = 'text') {
	await page.goto(`/?case=authored-save-source&input=${input}`);
	const selected = await action(page, button);
	if (input === 'paste') {
		await pasteRichText(page);
	} else {
		await page.keyboard.press('x');
	}
	const edited = await inspect(page);
	const narrowed = await action(page, 'Use narrower pages');
	const undone = await action(page, 'Undo');
	const redone = await action(page, 'Redo');
	const reopened = await action(page, 'Reopen chapter');
	return { selected, edited, narrowed, undone, redone, reopened };
}

type Trial = Awaited<ReturnType<typeof runComparison>>;

function checkTrial(trial: Trial, width: number, input: Snapshot['input']): void {
	const { selected, edited, narrowed, undone, redone } = trial;
	expect(selected).toMatchObject({ input, width, selectionReversed: true });
	expect(selected.selectedPages[0]).not.toBe(selected.selectedPages[1]);
	expect(selected.selectedText).toBe(selected.selectedReferenceText);
	expect(selected.snapshot.content).toBe(selected.before);
	expect(edited).toMatchObject({ phase: 'edited', editError: null, undo: 1, redo: 0 });
	expect(narrowed).toMatchObject({ phase: 'narrowed', width: 260, undo: 1, redo: 0 });
	expect(undone).toMatchObject({ phase: 'undone', undo: 0, redo: 1 });
	expect(redone).toMatchObject({ phase: 'redone', width: 260, undo: 1, redo: 0 });
	expect(narrowed.layoutTransactions).toBeGreaterThan(0);
	for (const phase of [selected, edited, narrowed, undone, redone, trial.reopened]) {
		expect(phase.layoutError).toBeNull();
		expect(phase.overflowing).toBe(0);
	}
}

function checkAuthored(trial: Trial): void {
	for (const phase of [trial.edited, trial.narrowed, trial.redone, trial.reopened]) {
		expect(phase.snapshot).toEqual({ content: trial.selected.after, error: null });
		expect(phase.displayed).toEqual(phase.snapshot);
	}
	expect(trial.reopened).toMatchObject({ phase: 'reopened', width: 450, undo: 0, redo: 0 });
	expect(trial.undone.snapshot.content).toBe(trial.selected.before);
}

function checkMarkedRefusal(marked: Trial, authored: Trial): void {
	expect(marked.selected.after).toBe(authored.selected.after);
	const { undone } = marked;
	expect(undone.visibleText).toBe(authored.undone.visibleText);
	// A two-paragraph paste can leave an unmatched layout token after Undo at some page geometries.
	if (marked.selected.input === 'paste' && undone.snapshot.content === null) {
		expect(undone.snapshot.error).toBe(
			'Error: Outgoing layout token has no match at the next direct page boundary',
		);
	} else {
		expect(undone.snapshot).toEqual({ content: marked.selected.before, error: null });
	}
	for (const phase of [marked.edited, marked.narrowed, marked.redone, marked.reopened]) {
		expect(phase.snapshot.content).toBeNull();
		expect(phase.snapshot.error).toContain('Outgoing layout token has no match');
		expect(phase.visibleText).toBe(authored.redone.visibleText);
	}
	expect(marked.reopened).toMatchObject({ phase: 'reopen-refused', width: 260, undo: 1, redo: 0 });
}

const selectionGestures = { mouse: dragAcrossPages, keyboard: extendSelectionAcrossPages };
for (const [device, selectRange] of Object.entries(selectionGestures)) {
	for (const reversed of [false, true]) {
		const direction = reversed ? 'backward' : 'forward';
		test(`replace a ${direction} ${device} selection across two displayed pages`, async ({
			page,
		}) => {
			await page.setViewportSize({ width: 1100, height: 950 });
			await page.goto('/?case=authored-save-source');
			const prepared = await action(page, 'Keep authored at 520');
			expect(prepared.selectedPages[0]).not.toBe(prepared.selectedPages[1]);
			await selectRange(page, reversed);
			const readSelection = page.getByRole('button', { name: 'Read current selection' });
			const [lastPage, firstPage] = prepared.selectedPages;
			const selectedPages = reversed ? [lastPage, firstPage] : [firstPage, lastPage];
			await expect
				.poll(async () => {
					await readSelection.dispatchEvent('click');
					return inspect(page);
				})
				.toMatchObject({
					selectedText: prepared.selectedReferenceText,
					selectionReversed: reversed,
					selectedPages,
					snapshot: prepared.snapshot,
					undo: 0,
				});
			await expect.poll(() => page.evaluate(() => window.getSelection()?.isCollapsed)).toBe(false);

			await page.keyboard.press('x');
			const edited = await inspect(page);
			expect(edited).toMatchObject({ phase: 'edited', editError: null, undo: 1, redo: 0 });
			expect(edited.snapshot).toEqual({ content: prepared.after, error: null });
			expect(edited.displayed).toEqual(edited.snapshot);
			expect(edited.inputSelection?.model).toBeDefined();
			expect(edited.inputSelection?.browser).toEqual(edited.inputSelection?.model);

			const narrowed = await action(page, 'Use narrower pages');
			expect(narrowed).toMatchObject({ width: 260, undo: 1, redo: 0, snapshot: edited.snapshot });
			const undone = await action(page, 'Undo');
			expect(undone).toMatchObject({
				undo: 0,
				redo: 1,
				selectionReversed: reversed,
				selectedText: prepared.selectedReferenceText,
				snapshot: { content: prepared.before, error: null },
			});
			const redone = await action(page, 'Redo');
			expect(redone).toMatchObject({ undo: 1, redo: 0, snapshot: edited.snapshot });
		});
	}
}

test('refuses a mismatched range and requires a new selection before retrying', async ({
	page,
}) => {
	await page.goto('/?case=authored-save-source');
	const prepared = await action(page, 'Keep authored at 520');
	const editor = page.locator('.ProseMirror[contenteditable="true"]');
	const outcome = await editor.evaluate((element) => {
		const selection = window.getSelection();
		const anchor = selection?.anchorNode;
		const head = selection?.focusNode;
		if (
			!selection ||
			!anchor ||
			!(head instanceof Text) ||
			selection.focusOffset + 1 >= head.length
		) {
			throw new Error('Expected the prepared selection to end inside a text node');
		}
		// Deliver the key in the same turn, before the browser can deliver selectionchange.
		const anchorOffset = selection.anchorOffset;
		const headOffset = selection.focusOffset + 1;
		selection.setBaseAndExtent(anchor, anchorOffset, head, headOffset);
		const key = new KeyboardEvent('keypress', { key: 'x', bubbles: true, cancelable: true });
		Object.defineProperty(key, 'charCode', { value: 'x'.charCodeAt(0) });
		const prevented = !element.dispatchEvent(key);
		const unchanged =
			selection.anchorNode === anchor &&
			selection.anchorOffset === anchorOffset &&
			selection.focusNode === head &&
			selection.focusOffset === headOffset;
		return { prevented, unchanged };
	});
	expect(outcome).toEqual({ prevented: true, unchanged: true });
	const refused = await inspect(page);
	const observed = refused.inputSelection;
	if (!observed) {
		throw new Error('The replacement hook did not record its selection');
	}
	expect(observed.browser).toEqual({
		anchor: observed.model.anchor,
		head: observed.model.head + 1,
	});
	const unchanged = {
		phase: 'selection-refused',
		undo: 0,
		redo: 0,
		snapshot: prepared.snapshot,
		displayed: prepared.displayed,
	};
	expect(refused).toMatchObject(unchanged);
	const status = page.getByRole('status');
	await expect(status).toContainText('Select the text again');
	await expect(editor).toBeFocused();

	const readSelection = page.getByRole('button', { name: 'Read current selection' });
	async function read(): Promise<Snapshot> {
		await readSelection.dispatchEvent('click');
		return inspect(page);
	}
	await expect
		.poll(read)
		.toMatchObject({ ...unchanged, selectedText: prepared.selectedReferenceText.slice(1) });
	await page.keyboard.press('x');
	const sameSelection = await inspect(page);
	expect(sameSelection).toMatchObject({
		...unchanged,
		inputSelection: { model: observed.browser, browser: observed.browser },
	});

	await page.keyboard.press('Shift+ArrowLeft');
	await expect
		.poll(read)
		.toMatchObject({ ...unchanged, selectedText: prepared.selectedReferenceText });
	await page.keyboard.press('x');
	const edited = await inspect(page);
	expect(edited).toMatchObject({ phase: 'edited', editError: null, undo: 1 });
	expect(edited.snapshot).toEqual({ content: prepared.after, error: null });
	await expect(status).toBeEmpty();
});

test('refuses replacement when the browser has no in-editor selection', async ({ page }) => {
	await page.goto('/?case=authored-save-source');
	const prepared = await action(page, 'Keep authored at 520');
	const editor = page.locator('.ProseMirror[contenteditable="true"]');
	const prevented = await editor.evaluate((element) => {
		window.getSelection()?.removeAllRanges();
		const key = new KeyboardEvent('keypress', { key: 'x', bubbles: true, cancelable: true });
		Object.defineProperty(key, 'charCode', { value: 'x'.charCodeAt(0) });
		return !element.dispatchEvent(key);
	});
	expect(prevented).toBe(true);
	expect(await inspect(page)).toMatchObject({
		phase: 'selection-refused',
		undo: 0,
		redo: 0,
		inputSelection: { browser: null },
		snapshot: prepared.snapshot,
		displayed: prepared.displayed,
	});
});

for (const width of [520, 360]) {
	test(`compare authored save sources after a two-paragraph replacement at ${width}px`, async ({
		page,
	}) => {
		const marked = await runComparison(page, `Mark layout at ${width}`);
		const authored = await runComparison(page, `Keep authored at ${width}`);
		await test.info().attach('save-source-comparison', {
			body: JSON.stringify({ marked, authored }, null, 2),
			contentType: 'application/json',
		});
		checkTrial(marked, width, 'text');
		checkTrial(authored, width, 'text');
		const editedBlocks: unknown = JSON.parse(authored.selected.after);
		expect(editedBlocks).toMatchObject([
			{ type: 'paragraph' },
			{
				type: 'paragraph',
				attrs: { indent: 2 },
				content: [
					{ type: 'text', text: 'The lantern glowx', marks: [{ type: 'bold' }] },
					{
						type: 'text',
						text: expect.stringMatching(/^dge in the early mist/),
						marks: [{ type: 'italic' }],
					},
				],
			},
			{ type: 'pageEnd' },
			{
				type: 'paragraph',
				content: [{ type: 'text', text: 'Keep this after the explicit break.' }],
			},
		]);
		const first = (editedBlocks as { content?: unknown }[])[0];
		expect(first.content).toBeUndefined();
		checkAuthored(authored);
		checkMarkedRefusal(marked, authored);
	});

	test(`compare authored save sources after a two-paragraph HTML paste at ${width}px`, async ({
		page,
	}) => {
		const marked = await runComparison(page, `Mark layout at ${width}`, 'paste');
		const authored = await runComparison(page, `Keep authored at ${width}`, 'paste');
		await test.info().attach('paste-save-source-comparison', {
			body: JSON.stringify({ marked, authored }, null, 2),
			contentType: 'application/json',
		});
		checkTrial(marked, width, 'paste');
		checkTrial(authored, width, 'paste');
		expect(marked.edited.pastedSlice).toEqual(authored.edited.pastedSlice);
		expect(authored.edited.pastedSlice).toMatchObject({
			openStart: 1,
			openEnd: 1,
			content: [{ type: 'paragraph' }, { type: 'paragraph' }],
		});
		const blocks: unknown = JSON.parse(authored.selected.after);
		expect(blocks).toMatchObject([
			{ type: 'paragraph' },
			{
				type: 'paragraph',
				attrs: { indent: 2 },
				content: [
					{ type: 'text', text: 'The lantern glowHarbor order', marks: [{ type: 'bold' }] },
					{ type: 'text', text: ' stays.' },
				],
			},
			{
				type: 'paragraph',
				attrs: { indent: 0, align: 'left' },
				content: [
					{ type: 'text', text: 'Keep the map', marks: [{ type: 'italic' }] },
					{ type: 'text', text: ' nearby.' },
					{
						type: 'text',
						text: expect.stringMatching(/^dge in the early mist/),
						marks: [{ type: 'italic' }],
					},
				],
			},
			{ type: 'pageEnd' },
			{
				type: 'paragraph',
				content: [{ type: 'text', text: 'Keep this after the explicit break.' }],
			},
		]);
		expect((blocks as { content?: unknown }[])[0].content).toBeUndefined();
		checkAuthored(authored);
		checkMarkedRefusal(marked, authored);
	});
}
