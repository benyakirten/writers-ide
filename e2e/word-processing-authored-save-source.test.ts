import { expect, test, type Page } from '@playwright/test';

type Snapshot = {
	candidate: 'marked' | 'authored';
	phase: string;
	before: string;
	after: string;
	snapshot: { content: string | null; error: string | null };
	displayed: { content: string | null; error: string | null };
	editError: string | null;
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

async function runComparison(page: Page, button: string) {
	await page.goto('/?case=authored-save-source');
	const selected = await action(page, button);
	await page.keyboard.press('x');
	const edited = await inspect(page);
	const narrowed = await action(page, 'Use narrower pages');
	const undone = await action(page, 'Undo');
	const redone = await action(page, 'Redo');
	const reopened = await action(page, 'Reopen chapter');
	return { selected, edited, narrowed, undone, redone, reopened };
}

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
		for (const trial of [marked, authored]) {
			const { selected, edited, narrowed, undone, redone } = trial;
			expect(selected.width).toBe(width);
			expect(selected.selectedPages[0]).not.toBe(selected.selectedPages[1]);
			expect(selected.selectionReversed).toBe(true);
			expect(selected.selectedText).toBe(selected.selectedReferenceText);

			expect(selected.overflowing).toBe(0);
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
		expect(marked.selected.after).toBe(authored.selected.after);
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
		for (const phase of [authored.edited, authored.narrowed, authored.redone, authored.reopened]) {
			expect(phase.snapshot).toEqual({ content: authored.selected.after, error: null });
			expect(phase.displayed).toEqual(phase.snapshot);
		}
		expect(authored.reopened).toMatchObject({ phase: 'reopened', width: 450, undo: 0, redo: 0 });
		expect(authored.undone.snapshot.content).toBe(authored.selected.before);
		expect(marked.undone.snapshot.content).toBe(marked.selected.before);
		for (const phase of [marked.edited, marked.narrowed, marked.redone, marked.reopened]) {
			expect(phase.snapshot.content).toBeNull();
			expect(phase.snapshot.error).toContain('Outgoing layout token has no match');
			expect(phase.visibleText).toBe(authored.redone.visibleText);
		}
		expect(marked.reopened).toMatchObject({
			phase: 'reopen-refused',
			width: 260,
			undo: 1,
			redo: 0,
		});
	});
}
