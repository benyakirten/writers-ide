import { expect, test, type Page } from '@playwright/test';

type Snapshot = {
	authored: string | null;
	baseline: string;
	bootstrap: boolean;
	error: string | null;
	fragments: { heading: number; paragraph: number; filler: number };
	overflowing: number;
	pages: number;
	width: number;
	caret: { text: string; offset: number };
	undo: number;
	redo: number;
};

type Block = { type: string; content?: { text: string; marks?: { type: string }[] }[] };

async function inspect(page: Page): Promise<Snapshot> {
	const output = page.getByTestId('layout-markers-result');
	await expect(output).not.toHaveText('');
	return JSON.parse((await output.textContent()) ?? '');
}

function blocks(snapshot: Snapshot): Block[] {
	if (snapshot.authored === null) {
		throw new Error(snapshot.error ?? 'Missing authored content');
	}
	return JSON.parse(snapshot.authored);
}

function click(page: Page, name: string) {
	return page.getByRole('button', { name, exact: true }).click();
}

test.beforeEach(async ({ page }) => {
	await page.goto('/?case=layout-markers');
});

test('measured heading and paragraph fragments survive authored reopen and reflow', async ({
	page,
}) => {
	await click(page, 'Measure marked breaks');
	const measured = await inspect(page);
	expect(measured.error).toBeNull();
	expect(measured.fragments.heading).toBeGreaterThan(1);
	expect(measured.fragments.paragraph).toBeGreaterThan(1);
	expect(measured.overflowing).toBe(0);
	expect(measured.authored).toBe(measured.baseline);
	expect(blocks(measured).map(({ type }) => type)).toEqual([
		'heading',
		'heading',
		'paragraph',
		'pageEnd',
		'paragraph',
	]);
	expect(measured.undo).toBe(0);
	await click(page, 'Reopen authored chapter');
	const reopened = await inspect(page);
	expect(reopened.bootstrap).toBe(true);
	expect(reopened.authored).toBe(measured.authored);
	expect(reopened.fragments).toEqual(measured.fragments);
	expect(reopened.overflowing).toBe(0);
});

test('typing promotes filler and remains one undo step after reflow', async ({ page }) => {
	await click(page, 'Edit reunion filler');
	const initial = await inspect(page);
	expect(initial.fragments.filler).toBe(1);
	expect(blocks(initial)).toHaveLength(2);
	expect(blocks(initial)[0]).not.toHaveProperty('content');
	await page.keyboard.press('x');
	await expect.poll(async () => (await inspect(page)).fragments.filler).toBe(0);
	const edited = await inspect(page);
	expect(blocks(edited)[2].content).toEqual([{ type: 'text', text: 'x' }]);
	expect(edited.undo).toBe(1);
	await click(page, 'Reflow other block');
	const reflowed = await inspect(page);
	expect(reflowed.fragments.paragraph).toBe(1);
	expect(reflowed.authored).toBe(edited.authored);
	await page.keyboard.press('ControlOrMeta+z');
	const reverted = await inspect(page);
	expect(reverted.authored).toBe(initial.authored);
	expect(reverted.fragments.filler).toBe(1);
	expect(reverted.undo).toBe(0);
	expect(reverted.redo).toBe(1);
	await page.keyboard.press('ControlOrMeta+Shift+z');
	const restored = await inspect(page);
	expect(restored.authored).toBe(edited.authored);
	expect(restored.fragments.filler).toBe(0);
});

test('undo repairs a consumed endpoint when reflow split the paragraph being undone', async ({
	page,
}) => {
	await click(page, 'Edit reunion filler');
	const initial = await inspect(page);
	await page.keyboard.insertText('word');
	await expect.poll(async () => (await inspect(page)).fragments.filler).toBe(0);
	const edited = await inspect(page);
	expect(blocks(edited)[2].content).toEqual([{ type: 'text', text: 'word' }]);
	await click(page, 'Split the edited paragraph');
	const split = await inspect(page);
	expect(split.fragments.paragraph).toBe(1);
	expect(split.authored).toBe(edited.authored);
	expect(split.undo).toBe(1);

	for (let cycle = 0; cycle < 2; cycle++) {
		await page.keyboard.press('ControlOrMeta+z');
		const reverted = await inspect(page);
		expect(reverted.error).toBeNull();
		expect(reverted.authored).toBe(initial.authored);
		expect(reverted.fragments).toEqual(initial.fragments);
		expect(reverted.undo).toBe(0);
		expect(reverted.redo).toBe(1);
		await page.keyboard.press('ControlOrMeta+Shift+z');
		const restored = await inspect(page);
		expect(restored.authored).toBe(split.authored);
		expect(restored.fragments).toEqual(split.fragments);
		expect(restored.undo).toBe(1);
		expect(restored.redo).toBe(0);
	}
});

test('redo remaps a multi-split edit after an intervening reflow at a narrower width', async ({
	page,
}) => {
	await click(page, 'Start width trial');
	const initial = await inspect(page);
	expect(initial.width).toBe(560);
	expect(initial.overflowing).toBe(0);
	expect(initial.fragments.filler).toBe(1);
	expect(blocks(initial)).toHaveLength(2);
	expect(blocks(initial)[0]).not.toHaveProperty('content');
	await page.keyboard.press('ControlOrMeta+b');
	await page.keyboard.insertText('abcdefgh');
	await expect.poll(async () => (await inspect(page)).fragments.filler).toBe(0);
	const edited = await inspect(page);
	expect(blocks(edited)[2].content).toEqual([
		{ type: 'text', marks: [{ type: 'bold' }], text: 'abcdefgh' },
	]);
	await click(page, 'Split the edited paragraph');
	await click(page, 'Split the edited paragraph');
	const split = await inspect(page);
	expect(split.fragments.paragraph).toBe(2);
	expect(split.authored).toBe(edited.authored);
	expect(split.undo).toBe(1);

	await page.keyboard.press('ControlOrMeta+z');
	const undone = await inspect(page);
	expect(undone.authored).toBe(initial.authored);
	expect(undone.fragments.filler).toBe(1);
	expect(undone.caret).toEqual({ text: '', offset: 0 });
	expect(undone.undo).toBe(0);
	expect(undone.redo).toBe(1);

	await click(page, 'Reflow at a narrower width');
	const reflowed = await inspect(page);
	expect(reflowed.width).toBe(225);
	expect(reflowed.pages).toBeGreaterThan(undone.pages);
	expect(reflowed.fragments.paragraph).toBeGreaterThan(0);
	expect(reflowed.overflowing).toBe(0);
	expect(reflowed.authored).toBe(initial.authored);
	expect(reflowed.redo).toBe(1);

	await page.keyboard.press('ControlOrMeta+Shift+z');
	const redone = await inspect(page);
	expect(redone.authored).toBe(edited.authored);
	expect(redone.fragments.paragraph).toBe(reflowed.fragments.paragraph + 2);
	expect(redone.caret).toEqual(split.caret);
	expect(redone.overflowing).toBe(0);
	expect(redone.undo).toBe(1);
	expect(redone.redo).toBe(0);
});

for (const scenario of ['Edit reunion filler', 'Edit continuation'] as const) {
	test(`Enter has one authored effect: ${scenario}`, async ({ page }) => {
		await click(page, scenario);
		const initial = await inspect(page);
		expect(blocks(initial)).toHaveLength(2);
		await page.keyboard.press('Enter');
		const edited = await inspect(page);
		const content = blocks(edited);
		expect(content).toHaveLength(3);
		if (scenario === 'Edit reunion filler') {
			expect(initial.fragments.filler).toBe(1);
			expect(edited.fragments.filler).toBe(0);
			expect(content[2]).not.toHaveProperty('content');
		} else {
			expect(initial.fragments.paragraph).toBe(1);
			expect(edited.fragments.paragraph).toBe(0);
			expect(content[1].content?.[0].text).toBe('Head ');
			expect(content[2].content?.[0].text).toBe('tail');
		}
		expect(edited.undo).toBe(1);
		await page.keyboard.press('ControlOrMeta+z');
		expect((await inspect(page)).authored).toBe(initial.authored);
		await page.keyboard.press('ControlOrMeta+Shift+z');
		expect((await inspect(page)).authored).toBe(edited.authored);
	});
}

test('a displaced endpoint refuses normalization and preserves the live editor', async ({
	page,
}) => {
	await click(page, 'Displace an endpoint');
	const unresolved = await inspect(page);
	expect(unresolved.authored).toBeNull();
	expect(unresolved.error).toContain('no match');
	const editor = page.locator('.ProseMirror');
	await expect(editor).toContainText('Unrelated paragraph');
	await expect(editor).toContainText('tail');
});
