import { expect, test } from '@playwright/test';

const sample = {
	title: 'First chapter',
	document: JSON.stringify({
		type: 'doc',
		content: [
			{
				type: 'heading',
				attrs: { level: 2 },
				content: [
					{ type: 'text', text: 'The lantern swung above the empty road. '.repeat(11).trimEnd() },
				],
			},
			{ type: 'pageEnd' },
			{
				type: 'paragraph',
				content: [{ type: 'text', text: 'After the explicit break.', marks: [{ type: 'italic' }] }],
			},
		],
	}),
};

test('recorded project snapshots restore real text and outline edits together', async ({
	page,
}) => {
	await page.addInitScript((a) => {
		type Snapshot = typeof a;
		type Revision = { id: string; parent: string | null; snapshot: Snapshot };
		type Request = { kind: string; base?: string; target?: string } & Partial<Snapshot>;
		const initial: Revision = { id: 'aaaa1111', parent: null, snapshot: a };
		const revisions = new Map([[initial.id, initial]]);
		let current = initial;
		let saved = initial;
		function invoke(command: string, { request }: { request: Request }) {
			if (command !== 'manuscript_history_trial') {
				throw new Error(`Unexpected command ${command}`);
			}
			if (request.kind !== 'status' && request.base !== current.id) {
				throw new Error('Stale trial operation');
			}
			switch (request.kind) {
				case 'status':
					break;
				case 'record': {
					const { title, document } = request;
					if (!title || !document) {
						throw new Error('Expected a complete project snapshot');
					}
					const id = revisions.size === 1 ? 'bbbb2222' : 'cccc3333';
					current = { id, parent: current.id, snapshot: { title, document } };
					revisions.set(id, current);
					break;
				}
				case 'undo':
					current = revisions.get(current.parent!)!;
					break;
				case 'visit':
					current = revisions.get(request.target!)!;
					break;
				case 'save':
					saved = current;
					break;
				case 'reopen':
					current = saved;
					break;
				default:
					throw new Error(`Unexpected operation ${request.kind}`);
			}
			return Promise.resolve({
				active: current.id,
				saved: saved.id,
				parent: current.parent,
				snapshot: current.snapshot,
				revisions: Array.from(revisions.values(), ({ id, parent, snapshot }) => ({
					id,
					parent,
					title: snapshot.title,
				})),
			});
		}
		Reflect.set(window, '__TAURI_INTERNALS__', { invoke });
	}, sample);

	const title = page.getByRole('textbox', { name: 'Outline title' });
	const chapter = page.locator('.ProseMirror');
	const pointer = page.getByTestId('git-trial-current');
	const record = page.getByRole('button', { name: 'Record revision' });
	const save = page.getByRole('button', { name: 'Save revision' });
	const revisions = page.getByRole('list', { name: 'Retained revisions' });
	await page.goto('/?case=git-history-trial');
	await expect(title).toHaveValue('First chapter');
	await expect(chapter.getByRole('heading')).not.toHaveCount(1);
	await page.getByRole('button', { name: 'Select across marked boundary' }).click();
	const selected = await page.evaluate(() => window.getSelection()?.toString());
	expect(selected).toBeTruthy();
	await page.keyboard.insertText('X');
	await expect(chapter).toContainText('X');
	await title.fill('Outline B');
	await save.click();
	await expect(page.getByRole('alert')).toContainText('Record the current edits');
	await expect(pointer).toHaveText('Current: aaaa1111 · Saved: aaaa1111');
	await record.click();
	await expect(pointer).toHaveText('Current: bbbb2222 · Saved: aaaa1111');
	await page.getByRole('button', { name: 'Undo revision' }).click();
	await expect(title).toHaveValue('First chapter');
	await expect(chapter).not.toContainText('X');
	await title.fill('Outline C');
	await record.click();
	await expect(pointer).toHaveText('Current: cccc3333 · Saved: aaaa1111');
	await revisions.getByRole('button', { name: /Outline B/ }).click();
	await expect(title).toHaveValue('Outline B');
	await expect(chapter).toContainText('X');
	await save.click();
	await expect(pointer).toHaveText('Current: bbbb2222 · Saved: bbbb2222');
	await revisions.getByRole('button', { name: /Outline C/ }).click();
	await expect(chapter).not.toContainText('X');
	await page.getByRole('button', { name: 'Reopen saved revision' }).click();
	await expect(title).toHaveValue('Outline B');
	await expect(chapter).toContainText('X');
	await expect(chapter.locator('em')).toHaveText('After the explicit break.');
	await expect(revisions.getByRole('button')).toHaveCount(3);
	await revisions.getByRole('button', { name: /First chapter/ }).click();
	await expect(title).toHaveValue('First chapter');
	await revisions.getByRole('button', { name: /Outline C/ }).click();
	await expect(title).toHaveValue('Outline C');
	await expect(pointer).toHaveText('Current: cccc3333 · Saved: bbbb2222');
});
