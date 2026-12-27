import { expect, test } from '@playwright/test';

function chapterBody(place: string, tail: string): string {
	return JSON.stringify({
		type: 'doc',
		content: [
			{
				type: 'heading',
				attrs: { level: 2 },
				content: [
					{
						type: 'text',
						text: `The lantern swung above the empty ${place}. `.repeat(11).trimEnd(),
					},
				],
			},
			{ type: 'pageEnd' },
			{
				type: 'paragraph',
				content: [{ type: 'text', text: tail, marks: [{ type: 'italic' }] }],
			},
		],
	});
}

const sample = {
	title: 'First chapter',
	outline: [
		{ id: '1', title: 'Chapter 1' },
		{ id: '2', title: 'Chapter 2' },
	],
	documents: [
		chapterBody('road', 'After the explicit break.'),
		chapterBody('quay', 'Chapter two after the explicit break.'),
	],
};

test('recorded project snapshots restore real edits to two chapters and the outline together', async ({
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
					const { title, outline, documents } = request;
					if (!title || !outline || documents?.length !== 2) {
						throw new Error('Expected a complete project snapshot');
					}
					const id = revisions.size === 1 ? 'bbbb2222' : 'cccc3333';
					current = { id, parent: current.id, snapshot: { title, outline, documents } };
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
	const first = page.getByRole('button', { name: 'Chapter 1', exact: true });
	const second = page.getByRole('button', { name: 'Chapter 2', exact: true });
	const selectSplit = page.getByRole('button', { name: 'Select across marked boundary' });
	const revisions = page.getByRole('list', { name: 'Retained revisions' });
	await page.goto('/?case=git-history-trial');
	await expect(title).toHaveValue('First chapter');
	await expect(chapter.getByRole('heading')).not.toHaveCount(1);
	await selectSplit.click();
	const selected = await page.evaluate(() => window.getSelection()?.toString());
	expect(selected).toBeTruthy();
	await page.keyboard.insertText('X');
	await expect(chapter).toContainText('X');
	await second.click();
	await expect(chapter).not.toContainText('X');
	await selectSplit.click();
	await page.keyboard.insertText('Y');
	await expect(chapter).toContainText('Y');
	await first.click();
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
	await second.click();
	await expect(chapter).not.toContainText('Y');
	await selectSplit.click();
	await page.keyboard.insertText('Z');
	await title.fill('Outline C');
	await record.click();
	await expect(pointer).toHaveText('Current: cccc3333 · Saved: aaaa1111');
	const alternatives = revisions.getByRole('list', {
		name: 'Continues from First chapter (aaaa1111)',
	});
	const branchB = alternatives.getByRole('button', { name: /Outline B/ });
	const branchC = alternatives.getByRole('button', { name: /Outline C/ });
	await expect(revisions.getByText('2 continuations')).toBeVisible();
	await expect(alternatives.locator(':scope > li')).toHaveCount(2);
	await expect(branchC).toHaveAttribute('aria-current', 'true');
	await expect(page.getByText('Recording now continues from Outline C (cccc3333).')).toBeVisible();
	await branchB.click();
	await expect(title).toHaveValue('Outline B');
	await expect(chapter).toContainText('Y');
	await first.click();
	await expect(chapter).toContainText('X');
	await save.click();
	await expect(pointer).toHaveText('Current: bbbb2222 · Saved: bbbb2222');
	await branchC.click();
	await expect(branchC).toHaveAttribute('aria-current', 'true');
	await expect(
		alternatives.locator('[data-revision="bbbb2222"]').getByText('Saved', { exact: true }),
	).toBeVisible();
	await expect(branchB).not.toHaveAttribute('aria-current');
	await expect(chapter).not.toContainText('X');
	await second.click();
	await expect(chapter).toContainText('Z');
	await page.getByRole('button', { name: 'Reopen saved revision' }).click();
	await expect(title).toHaveValue('Outline B');
	await expect(chapter).toContainText('Y');
	await expect(chapter.locator('em')).toHaveText('Chapter two after the explicit break.');
	await first.click();
	await expect(chapter).toContainText('X');
	await expect(chapter.locator('em')).toHaveText('After the explicit break.');
	await expect(revisions.getByRole('button')).toHaveCount(3);
	await expect(alternatives.locator(':scope > li')).toHaveCount(2);
	await expect(branchB).toHaveAttribute('aria-current', 'true');
	await revisions.getByRole('button', { name: /First chapter/ }).click();
	await expect(title).toHaveValue('First chapter');
	await revisions.getByRole('button', { name: /Outline C/ }).click();
	await expect(title).toHaveValue('Outline C');
	await expect(pointer).toHaveText('Current: cccc3333 · Saved: bbbb2222');
});

test('the project copy preserves chapter identities and refuses an unverified visible draft', async ({
	page,
}) => {
	const source = {
		title: 'Existing project',
		outline: [...sample.outline, { id: '3', title: 'Chapter 3' }],
		documents: [
			...sample.documents,
			chapterBody('yard', 'Third chapter after the explicit break.'),
		],
	};
	await page.addInitScript((original) => {
		let current = original;
		let active = 'original';
		const revisions = [{ id: active, parent: null as string | null, title: original.title }];
		function state() {
			return {
				active,
				saved: 'original',
				parent: active === 'original' ? null : 'original',
				snapshot: current,
				revisions,
			};
		}
		function invoke(
			command: string,
			args?: { request: { kind: string; base: string } & typeof original },
		) {
			if (command === 'manuscript_history_copy_project') {
				return Promise.resolve(state());
			}
			const request = args?.request;
			if (
				command !== 'manuscript_history_trial' ||
				request?.kind !== 'record' ||
				request.base !== active
			) {
				throw new Error('Unexpected native command.');
			}
			Reflect.set(window, 'lastHistoryCopyCapture', request);
			const { title, outline, documents } = request;
			current = { title, outline, documents };
			const parent = active;
			active = 'snapshot';
			revisions.push({ id: active, parent, title });
			return Promise.resolve(state());
		}
		Reflect.set(window, '__TAURI_INTERNALS__', { invoke });
	}, source);
	await page.goto('/?case=git-history-trial&copy=1');
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	await expect(page.getByText('Current: original · Saved: original')).toBeVisible();
	const editor = page.locator('.ProseMirror');
	await page.getByRole('button', { name: 'Select across marked boundary' }).click();
	await page.keyboard.insertText('X');
	await expect(editor).toContainText('X');
	await page.getByRole('textbox', { name: 'Chapter title' }).fill('Renamed');
	await page.getByRole('button', { name: 'Move chapter down' }).click();
	const record = page.getByRole('button', { name: 'Record revision' });
	await record.click();
	await expect(page.getByText('Current: snapshot · Saved: original')).toBeVisible();
	const capture = await page.evaluate(() => Reflect.get(window, 'lastHistoryCopyCapture'));
	expect(capture.outline).toEqual([
		source.outline[1],
		{ id: '1', title: 'Renamed' },
		source.outline[2],
	]);
	expect(capture.documents[0]).toBe(source.documents[1]);
	expect(capture.documents[1]).toContain('X');
	expect(capture.documents[2]).toBe(source.documents[2]);

	await editor
		.getByRole('heading')
		.first()
		.evaluate((heading) => heading.append(' UNVERIFIED'));
	await page.evaluate(
		() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
	);
	await record.click();
	await expect(page.getByRole('alert')).toContainText(
		'The draft was left in place and no revision was written.',
	);
	await expect(editor).toContainText('UNVERIFIED');
	expect(await page.evaluate(() => Reflect.get(window, 'lastHistoryCopyCapture'))).toEqual(capture);
});
