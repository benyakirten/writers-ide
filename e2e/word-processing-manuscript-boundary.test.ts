import { expect, test, type Locator, type Page } from '@playwright/test';

type Block = { type: string; content?: { text: string; marks?: { type: string }[] }[] };
type Report = {
	chapters: { id: string; title: string; blocks: Block[] }[];
	undo: number;
	redo: number;
};

async function report(page: Page): Promise<Report> {
	const output = page.getByTestId('manuscript-report');
	await expect(output).not.toBeEmpty();
	return JSON.parse(await output.innerText());
}

async function openFixture(page: Page, paginated = false) {
	const name = paginated ? 'editable-manuscript-pages' : 'manuscript-boundary';
	await page.goto(`/?case=${name}`);
	const editor = page.getByRole('textbox', { name: 'Manuscript' });
	await expect(editor).toBeEditable();
	return editor;
}

async function placeCaret(block: Locator, edge: 'start' | 'end'): Promise<void> {
	await block.evaluate((element, edge) => {
		const text = element.querySelector('strong, em')?.firstChild;
		if (!text) {
			throw new Error('Expected marked text');
		}
		element.closest<HTMLElement>('[contenteditable]')?.focus();
		window.getSelection()?.collapse(text, edge === 'start' ? 0 : text.textContent?.length);
	}, edge);
}

async function expectUndoRedo(
	page: Page,
	original: Report,
	changed: Report,
	selection?: { anchor: number[]; head: number[] },
): Promise<void> {
	await page.keyboard.press('ControlOrMeta+z');
	await expect.poll(() => report(page)).toEqual({ ...original, redo: 1 });
	if (selection) {
		await expectSelection(page, selection.anchor, selection.head);
	}
	await page.keyboard.press('ControlOrMeta+Shift+z');
	await expect.poll(() => report(page)).toEqual(changed);
}

for (const { key, paragraph, edge } of [
	{ key: 'Delete', paragraph: 0, edge: 'end' },
	{ key: 'Backspace', paragraph: 1, edge: 'start' },
] as const) {
	test(`${key} removes the adjacent chapter boundary as one undoable edit`, async ({ page }) => {
		const editor = await openFixture(page);
		const original = await report(page);
		await placeCaret(editor.locator('p').nth(paragraph), edge);
		await page.keyboard.press(key);
		await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
		const changed = await report(page);
		const [first, second] = original.chapters;
		expect(changed).toEqual({
			chapters: [{ ...first, blocks: [...first.blocks, ...second.blocks] }],
			undo: 1,
			redo: 0,
		});
		await expectUndoRedo(page, original, changed);
	});
}

for (const action of ['Delete', 'replace', 'paste'] as const) {
	test(`${action} across the boundary keeps the unselected prose and explicit break`, async ({
		page,
	}) => {
		const editor = await openFixture(page);
		const original = await report(page);
		await editor.evaluate((element) => {
			const left = element.querySelector('strong')!.firstChild!;
			const right = element.querySelector('em')!.firstChild!;
			element.focus();
			window
				.getSelection()
				?.setBaseAndExtent(left, 'Keep this left; '.length, right, 'cut here; '.length);
		});
		await expect
			.poll(() => page.evaluate(() => window.getSelection()?.toString()))
			.toContain('cut here;');
		if (action === 'replace') {
			await page.keyboard.insertText('NEW ');
		} else if (action === 'paste') {
			await editor.evaluate((element) => {
				const clipboardData = new DataTransfer();
				clipboardData.setData('text/plain', 'NEW ');
				element.dispatchEvent(
					new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }),
				);
			});
		} else {
			await page.keyboard.press(action);
		}
		await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
		await expect(editor.locator('p').first()).toHaveText(
			`Keep this left; ${action === 'Delete' ? '' : 'NEW '}keep this right`,
		);
		await expect(editor.locator('strong')).toContainText('Keep this left;');
		await expect(editor.locator('em')).toHaveText('keep this right');
		const changed = await report(page);
		expect(changed.chapters.map((chapter) => chapter.id)).toEqual(['chapter-one']);
		expect(changed.chapters[0].blocks.slice(-2)).toEqual(original.chapters[1].blocks.slice(-2));
		expect(changed.undo).toBe(1);
		await expectUndoRedo(page, original, changed);
	});
}

const leftLength = 'Keep this left; cut here'.length;

async function expectSelection(page: Page, anchor: number[], head: number[]): Promise<void> {
	await expect(page.getByTestId('manuscript-report')).toHaveAttribute(
		'data-selection',
		JSON.stringify({ anchor, head }),
	);
}

for (const direction of ['forward', 'backward'] as const) {
	test(`Shift+Arrow extends a ${direction} selection across a chapter boundary`, async ({
		page,
	}) => {
		const editor = await openFixture(page);
		const original = await report(page);
		const forward = direction === 'forward';
		const edge = forward ? [0, leftLength] : [2, 0];
		const nextEdge = forward ? [2, 0] : [0, leftLength];
		const nextText = forward ? [2, 1] : [0, leftLength - 1];
		const key = forward ? 'Shift+ArrowRight' : 'Shift+ArrowLeft';
		await placeCaret(editor.locator('p').nth(forward ? 0 : 1), forward ? 'end' : 'start');
		await expectSelection(page, edge, edge);
		await page.keyboard.press(key);
		await expectSelection(page, edge, nextEdge);
		const reverseKey = forward ? 'Shift+ArrowLeft' : 'Shift+ArrowRight';
		await page.keyboard.press(reverseKey);
		await expectSelection(page, edge, edge);
		await page.keyboard.press(key);
		await expectSelection(page, edge, nextEdge);
		await page.keyboard.press(key);
		await expectSelection(page, edge, nextText);
		await expect
			.poll(() => page.evaluate(() => window.getSelection()?.toString().trim()))
			.toBe(forward ? 'c' : 'e');
		await expect.poll(() => report(page)).toEqual(original);

		await page.keyboard.press('Delete');
		await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
		const changed = await report(page);
		const expected = forward
			? 'Keep this left; cut hereut here; keep this right'
			: 'Keep this left; cut hercut here; keep this right';
		await expect(editor.locator('p').first()).toHaveText(expected);
		expect(changed.undo).toBe(1);
		await expectUndoRedo(page, original, changed, { anchor: edge, head: nextText });
	});
}

async function caretPoint(text: Locator, offset: number) {
	return text.evaluate((element, offset) => {
		const node = element.firstChild;
		if (!node) {
			throw new Error('Expected a text node to measure the drag endpoint');
		}
		const range = document.createRange();
		range.setStart(node, offset);
		range.collapse(true);
		const bounds = range.getBoundingClientRect();
		return { x: bounds.x, y: bounds.y + bounds.height / 2 };
	}, offset);
}

for (const direction of ['forward', 'backward'] as const) {
	test(`a ${direction} mouse drag selects through the chapter boundary`, async ({ page }) => {
		const editor = await openFixture(page);
		const original = await report(page);
		const leftOffset = 'Keep this left; '.length;
		const rightOffset = 'cut here; '.length;
		const left = await caretPoint(editor.locator('strong'), leftOffset);
		const right = await caretPoint(editor.locator('em'), rightOffset);
		const forward = direction === 'forward';
		const [start, end] = forward ? [left, right] : [right, left];
		await page.mouse.move(start.x, start.y);
		await page.mouse.down();
		await page.mouse.move(end.x, end.y, { steps: 12 });
		await page.mouse.up();
		const anchor = forward ? [0, leftOffset] : [2, rightOffset];
		const head = forward ? [2, rightOffset] : [0, leftOffset];
		await expectSelection(page, anchor, head);
		await expect.poll(() => report(page)).toEqual(original);

		await page.keyboard.press('Delete');
		await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
		await expect(editor.locator('p').first()).toHaveText('Keep this left; keep this right');
		const changed = await report(page);
		expect(changed.undo).toBe(1);
		await expectUndoRedo(page, original, changed, { anchor, head });
	});
}

test('keyboard selection survives page reflow before a cross-chapter replacement', async ({
	page,
}) => {
	const editor = await openFixture(page, true);
	const original = await report(page);
	const chapterTwo = editor.locator('p').nth(1);
	await expect(chapterTwo).toHaveAttribute('data-page-start', 'automatic');
	await expect(editor.locator('p').last()).toHaveAttribute('data-page-start', 'explicit');
	const before = await chapterTwo.boundingBox();
	const edge = [0, leftLength];
	const head = [2, 1];
	await placeCaret(editor.locator('p').first(), 'end');
	await expectSelection(page, edge, edge);
	await page.keyboard.press('Shift+ArrowRight');
	await expectSelection(page, edge, [2, 0]);
	await page.keyboard.press('Shift+ArrowRight');
	await expectSelection(page, edge, head);

	await page.getByRole('button', { name: 'Use wide pages' }).click();
	await expect(chapterTwo).not.toHaveAttribute('data-page-start');
	const after = await chapterTwo.boundingBox();
	if (!before || !after) {
		throw new Error('Expected Chapter Two to be visible before and after reflow');
	}
	expect(before.y - after.y).toBeGreaterThan(30);
	await expectSelection(page, edge, head);
	await expect.poll(() => report(page)).toEqual(original);
	await page.keyboard.insertText('N');
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
	await expect(editor.locator('p').first()).toHaveText(
		'Keep this left; cut hereNut here; keep this right',
	);
	const changed = await report(page);
	expect(changed.chapters.map(({ id }) => id)).toEqual(['chapter-one']);
	expect(changed.chapters[0].blocks.slice(-2)).toEqual(original.chapters[1].blocks.slice(-2));
	expect(changed.undo).toBe(1);

	await page.getByRole('button', { name: 'Use narrow pages' }).click();
	await page.keyboard.press('ControlOrMeta+z');
	await expect.poll(() => report(page)).toEqual({ ...original, redo: 1 });
	await expectSelection(page, edge, head);
	await expect(chapterTwo).toHaveAttribute('data-page-start', 'automatic');
	await page.keyboard.press('ControlOrMeta+Shift+z');
	await expect.poll(() => report(page)).toEqual(changed);
});

test('a backward mouse drag crosses the measured page gap and merges only on Delete', async ({
	page,
}) => {
	const editor = await openFixture(page, true);
	const original = await report(page);
	await expect(editor.locator('p').nth(1)).toHaveAttribute('data-page-start', 'automatic');
	const leftOffset = 'Keep this left; '.length;
	const rightOffset = 'cut here; '.length;
	const left = await caretPoint(editor.locator('strong'), leftOffset);
	const right = await caretPoint(editor.locator('em'), rightOffset);
	expect(right.y - left.y).toBeGreaterThan(32);
	await page.mouse.move(right.x, right.y);
	await page.mouse.down();
	await page.mouse.move(left.x, left.y, { steps: 16 });
	await page.mouse.up();
	const anchor = [2, rightOffset];
	const head = [0, leftOffset];
	await expectSelection(page, anchor, head);
	await expect.poll(() => report(page)).toEqual(original);
	await page.keyboard.press('Delete');
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
	await expect(editor.locator('p').first()).toHaveText('Keep this left; keep this right');
	const changed = await report(page);
	expect(changed.undo).toBe(1);
	await expectUndoRedo(page, original, changed, { anchor, head });
});

test('scrolling to the next page keeps Chapter Two in the same editable surface', async ({
	page,
}) => {
	const width = 500;
	await page.setViewportSize({ width, height: 500 });
	const editor = await openFixture(page, true);
	const first = editor.locator('p').first();
	const second = editor.locator('p').nth(1);
	await expect(second).toHaveAttribute('data-page-start', 'automatic');
	const original = await report(page);
	const firstBounds = await first.boundingBox();
	const secondBounds = await second.boundingBox();
	if (!firstBounds || !secondBounds) {
		throw new Error('Expected both chapter paragraphs to have layout bounds');
	}

	// Cut the viewport in the measured gap, independent of the heading and button heights.
	const firstBottom = firstBounds.y + firstBounds.height;
	const height = Math.floor((firstBottom + secondBounds.y) / 2);
	await page.setViewportSize({ width, height });
	await expect(first).toBeInViewport({ ratio: 1 });
	await expect(second).not.toBeInViewport();
	await page.mouse.move(
		firstBounds.x + firstBounds.width / 2,
		firstBounds.y + firstBounds.height / 2,
	);
	await page.mouse.wheel(0, secondBounds.y - firstBounds.y);
	await expect(second).toBeInViewport();
	await placeCaret(second, 'start');
	await expectSelection(page, [2, 0], [2, 0]);
	await page.keyboard.insertText('New prose: ');
	await expect(second).toHaveText('New prose: cut here; keep this right');
	const changed = await report(page);
	expect(changed.chapters.map(({ id }) => id)).toEqual(['chapter-one', 'chapter-two']);
	expect(changed.chapters[0]).toEqual(original.chapters[0]);
	await expectUndoRedo(page, original, changed);
});

async function openSpanningParagraph(page: Page, stacked: boolean): Promise<Locator> {
	const route = stacked ? 'editable-stacked-paragraph' : 'editable-spanning-paragraph';
	await page.goto(`/?case=${route}`);
	const editor = page.getByRole('textbox', { name: 'Manuscript' });
	await expect(editor).toBeEditable();
	return editor.locator('p');
}

async function measureParagraphBreak(paragraph: Locator, stacked: boolean) {
	return paragraph.evaluate((element, stacked) => {
		const editor = element.closest<HTMLElement>('[contenteditable]');
		if (!editor) {
			throw new Error('Expected a paragraph in the editable surface');
		}
		const rightEdge = editor.getBoundingClientRect().right;
		const gap = element.querySelector('[data-stacked-page-gap]')?.getBoundingClientRect();
		if (stacked && !gap) {
			throw new Error('Expected a measured page gap inside the paragraph');
		}
		const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
		const range = document.createRange();
		const points: { offset: number; x: number; y: number; followingPage: boolean }[] = [];
		let base = 0;
		let text = walker.nextNode();
		while (text) {
			const length = text.textContent?.length ?? 0;
			for (let i = 0; i < length; i++) {
				range.setStart(text, i);
				range.setEnd(text, i + 1);
				const box = range.getBoundingClientRect();
				if (box.width > 0) {
					points.push({
						offset: base + i,
						x: box.left + box.width / 4,
						y: box.top + box.height / 2,
						followingPage: gap ? box.top >= gap.bottom : box.left > rightEdge,
					});
				}
			}
			base += length;
			text = walker.nextNode();
		}
		const index = points.findIndex(({ followingPage }) => followingPage);
		if (index < 4 || index + 3 >= points.length) {
			throw new Error('Expected visible text on both sides of the first page break');
		}
		return { offset: points[index].offset, first: points[index - 4], second: points[index + 3] };
	}, stacked);
}

for (const stacked of [false, true]) {
	const layout = stacked ? 'stacked pages' : 'columns';
	for (const input of ['keyboard', 'mouse'] as const) {
		for (const direction of ['forward', 'backward'] as const) {
			test(`${input} selects a paragraph across ${layout} ${direction} and preserves the range on resize`, async ({
				page,
			}) => {
				const paragraph = await openSpanningParagraph(page, stacked);
				if (stacked) {
					await expect(paragraph.locator('[data-stacked-page-gap]')).toBeVisible();
				}
				const original = await report(page);
				const chapter = original.chapters[0];
				const [paragraphBlock] = chapter.blocks;
				const [opening, prose, ending] = paragraphBlock.content!;
				const text = opening.text + prose.text + ending.text;
				const before = await measureParagraphBreak(paragraph, stacked);
				if (stacked) {
					expect(before.second.y - before.first.y).toBeGreaterThan(40);
				}
				const forward = direction === 'forward';
				const [start, end] = forward
					? [before.first, before.second]
					: [before.second, before.first];
				const anchor = [0, start.offset];
				const head = [0, end.offset];
				const from = before.first.offset;
				const to = before.second.offset;
				expect(from).toBeGreaterThan(opening.text.length);
				expect(to).toBeLessThan(opening.text.length + prose.text.length);
				if (input === 'keyboard') {
					await page.mouse.click(start.x, start.y);
					await expectSelection(page, anchor, anchor);
					const key = forward ? 'Shift+ArrowRight' : 'Shift+ArrowLeft';
					for (let i = from; i < to; i++) {
						await page.keyboard.press(key);
					}
				} else {
					await page.mouse.move(start.x, start.y);
					await page.mouse.down();
					await page.mouse.move(end.x, end.y, { steps: 16 });
					await page.mouse.up();
				}
				await expectSelection(page, anchor, head);
				const selectedText = text.slice(from, to);
				await expect
					.poll(() => page.evaluate(() => window.getSelection()?.toString()))
					.toBe(selectedText);

				await page.getByRole('button', { name: 'Use wide pages' }).click();
				await expect
					.poll(async () => (await measureParagraphBreak(paragraph, stacked)).offset)
					.toBeGreaterThan(to);
				await expectSelection(page, anchor, head);
				await expect
					.poll(() => page.evaluate(() => window.getSelection()?.toString()))
					.toBe(selectedText);
				await expect.poll(() => report(page)).toEqual(original);

				const replacement = input === 'keyboard' ? '[new]' : '';
				if (input === 'keyboard') {
					await page.keyboard.insertText(replacement);
				} else {
					await page.keyboard.press('Delete');
				}
				const expectedProse =
					prose.text.slice(0, from - opening.text.length) +
					replacement +
					prose.text.slice(to - opening.text.length);
				const expected = {
					chapters: [
						{
							...chapter,
							blocks: [
								{
									...paragraphBlock,
									content: [opening, { ...prose, text: expectedProse }, ending],
								},
							],
						},
					],
					undo: 1,
					redo: 0,
				};
				await expect.poll(() => report(page)).toEqual(expected);
				await expect(paragraph).toHaveCount(1);
				await page.getByRole('button', { name: 'Use narrow pages' }).click();
				await expectUndoRedo(page, original, expected, { anchor, head });
			});
		}
	}
}

async function openStackedManuscript(page: Page): Promise<Locator> {
	await page.goto('/?case=editable-stacked-manuscript');
	const editor = page.getByRole('textbox', { name: 'Manuscript' });
	await expect(editor).toBeEditable();
	await expect(editor.locator('[data-stacked-page-gap]')).toBeVisible();
	return editor;
}

for (const direction of ['forward', 'backward'] as const) {
	test(`a ${direction} drag across both the stacked page gap and chapter marker merges one range`, async ({
		page,
	}) => {
		const editor = await openStackedManuscript(page);
		const first = editor.locator('p').first();
		const second = editor.locator('p').nth(1);
		const before = await measureParagraphBreak(first, true);
		const rightOffset = 'cut here; '.length;
		const right = await caretPoint(second.locator('em'), rightOffset);
		expect(right.y).toBeGreaterThan(before.second.y);
		const forward = direction === 'forward';
		const [start, end] = forward ? [before.first, right] : [right, before.first];
		const leftPosition = [0, before.first.offset];
		const rightPosition = [2, rightOffset];
		const [anchor, head] = forward ? [leftPosition, rightPosition] : [rightPosition, leftPosition];
		const original = await report(page);

		await page.mouse.move(start.x, start.y);
		await page.mouse.down();
		await page.mouse.move(end.x, end.y, { steps: 20 });
		await page.mouse.up();
		await expectSelection(page, anchor, head);
		await page.getByRole('button', { name: 'Use wide pages' }).click();
		await expect
			.poll(async () => (await measureParagraphBreak(first, true)).offset)
			.toBeGreaterThan(before.offset);
		await expectSelection(page, anchor, head);
		await expect.poll(() => report(page)).toEqual(original);

		const replacement = forward ? '[joined]' : '';
		if (forward) {
			await page.keyboard.insertText(replacement);
		} else {
			await page.keyboard.press('Delete');
		}
		await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
		const [leftChapter, rightChapter] = original.chapters;
		const [leftBlock] = leftChapter.blocks;
		const [opening, prose] = leftBlock.content!;
		const [rightBlock, ...keptBlocks] = rightChapter.blocks;
		const [rightText] = rightBlock.content!;
		const keptLeft = prose.text.slice(0, before.first.offset - opening.text.length);
		const keptRight = rightText.text.slice(rightOffset);
		const joined = [
			opening,
			{ ...prose, text: keptLeft + replacement },
			{ ...rightText, text: keptRight },
		];
		const expected = {
			chapters: [{ ...leftChapter, blocks: [{ ...leftBlock, content: joined }, ...keptBlocks] }],
			undo: 1,
			redo: 0,
		};
		await expect.poll(() => report(page)).toEqual(expected);
		await page.getByRole('button', { name: 'Use narrow pages' }).click();
		await expectUndoRedo(page, original, expected, { anchor, head });
	});
}

test('an edit across only the stacked page gap does not merge chapters', async ({ page }) => {
	const editor = await openStackedManuscript(page);
	const first = editor.locator('p').first();
	const original = await report(page);
	const { first: start, second: end } = await measureParagraphBreak(first, true);
	const anchor = [0, start.offset];
	const head = [0, end.offset];
	await page.mouse.click(start.x, start.y);
	await expectSelection(page, anchor, anchor);
	for (let offset = start.offset; offset < end.offset; offset++) {
		await page.keyboard.press('Shift+ArrowRight');
	}
	await expectSelection(page, anchor, head);
	await page.keyboard.press('Delete');
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(1);
	const [leftChapter, rightChapter] = original.chapters;
	const [block] = leftChapter.blocks;
	const [opening, prose, ending] = block.content!;
	const prefix = prose.text.slice(0, start.offset - opening.text.length);
	const suffix = prose.text.slice(end.offset - opening.text.length);
	const editedBlock = { ...block, content: [opening, { ...prose, text: prefix + suffix }, ending] };
	const expected = {
		chapters: [{ ...leftChapter, blocks: [editedBlock] }, rightChapter],
		undo: 1,
		redo: 0,
	};
	await expect.poll(() => report(page)).toEqual(expected);
	await expectUndoRedo(page, original, expected, { anchor, head });
});

test('scrolling past the stacked page gap reaches the next chapter in the same editor', async ({
	page,
}) => {
	const height = 240;
	await page.setViewportSize({ width: 500, height });
	const editor = await openStackedManuscript(page);
	const first = editor.locator('p').first();
	const second = editor.locator('p').nth(1);
	const secondBounds = await second.boundingBox();
	if (!secondBounds) {
		throw new Error('Expected Chapter Two below the first page');
	}
	await expect(first).toBeInViewport();
	await expect(second).not.toBeInViewport();
	await page.mouse.move(100, 150);
	await page.mouse.wheel(0, secondBounds.y - height / 2);
	await expect(second).toBeInViewport();

	const original = await report(page);
	const [left, right] = original.chapters;
	const leftLength = left.blocks[0].content!.reduce((length, part) => length + part.text.length, 0);
	const anchor = [2, 0];
	const head = [0, leftLength];
	await placeCaret(second, 'start');
	await expectSelection(page, anchor, anchor);
	await page.keyboard.press('Shift+ArrowLeft');
	await expectSelection(page, anchor, head);
	await page.keyboard.press('Delete');
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
	const [leftBlock] = left.blocks;
	const [opening, prose, ending] = leftBlock.content!;
	const [rightBlock, ...keptBlocks] = right.blocks;
	const [rightText] = rightBlock.content!;
	const joinedText = { ...ending, text: ending.text + rightText.text };
	const joined = { ...leftBlock, content: [opening, prose, joinedText] };
	const expected = {
		chapters: [{ ...left, blocks: [joined, ...keptBlocks] }],
		undo: 1,
		redo: 0,
	};
	await expect.poll(() => report(page)).toEqual(expected);
	await expectUndoRedo(page, original, expected, { anchor, head });
});

test('deleting an explicit page break leaves the chapter boundary intact', async ({ page }) => {
	const editor = await openFixture(page);
	await placeCaret(editor.locator('p').nth(1), 'end');
	await page.keyboard.press('Delete');
	await expect(editor.getByRole('separator', { name: 'Explicit page break' })).toHaveCount(0);
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(1);
	expect((await report(page)).chapters.map((chapter) => chapter.id)).toEqual([
		'chapter-one',
		'chapter-two',
	]);
});
