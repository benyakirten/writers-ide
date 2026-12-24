import { expect, test, type Page } from '@playwright/test';

const firstId = '11111111111111111111111111111111';
const secondId = '22222222222222222222222222222222';
const original = {
	commit: 'first-commit',
	title: 'Draft Novel',
	chapters: [
		{ id: firstId, title: 'First' },
		{ id: secondId, title: 'Second' },
	],
};
const blank = JSON.stringify({ type: 'doc', content: [{ type: 'paragraph' }] });
const receipt = { commit: 'next-commit', visibleFilesCurrent: true, indexCurrent: true };

type Call = { command: string; args?: Record<string, unknown> };
type SaveArgs = {
	attempt: string;
	baseCommit: string;
	chapters: { id: string; title: string }[];
	edits: { id: string; document: string }[];
};
interface Handle {
	(call: Call): unknown;
}

async function mockDesktop(page: Page, handle: Handle): Promise<Call[]> {
	const calls: Call[] = [];
	await page.exposeFunction('invokeLocalProject', async (call: Call) => {
		calls.push(call);
		try {
			return { value: await handle(call) };
		} catch (error) {
			return { error: String(error) };
		}
	});
	await page.addInitScript(() => {
		const callbacks = new Map<number, (event: unknown) => void>();
		let listener: number | undefined;
		function transformCallback(callback: (event: unknown) => void): number {
			const id = callbacks.size + 1;
			callbacks.set(id, callback);
			return id;
		}
		async function invoke(command: string, args?: Record<string, unknown>) {
			if (command === 'plugin:event|listen' && args?.event === 'local-project-exit-requested') {
				listener = args.handler as number;
				return listener;
			}
			if (command === 'plugin:event|unlisten') {
				return;
			}
			const bridge = Reflect.get(window, 'invokeLocalProject') as Handle;
			const reply = (await bridge({ command, args })) as { value: unknown } | { error: string };
			if ('error' in reply) {
				throw reply.error;
			}
			return reply.value;
		}
		function emitExit(): void {
			if (listener === undefined) {
				throw new Error('No exit listener registered');
			}
			callbacks.get(listener)?.({ event: 'local-project-exit-requested', id: listener });
		}
		Object.defineProperties(window, {
			__writersIdeLocalProjects: { value: true },
			__TAURI_INTERNALS__: { value: { invoke, transformCallback } },
			__TAURI_EVENT_PLUGIN_INTERNALS__: { value: { unregisterListener() {} } },
			emitLocalProjectExit: { value: emitExit },
		});
	});
	return calls;
}

async function showProjects(page: Page): Promise<void> {
	await page.goto('/');
	await page.getByRole('button', { name: 'Projects', exact: true }).click();
}

function ui(page: Page) {
	const workspace = page.getByRole('region', { name: 'Local project workspace' });
	return {
		workspace,
		outline: workspace.getByRole('navigation', { name: 'Project outline' }),
		editor: workspace.getByRole('textbox', { name: 'Chapter text' }),
		button: (name: string) => workspace.getByRole('button', { name, exact: true }),
	};
}

function emitExit(page: Page): Promise<void> {
	return page.evaluate(() => Reflect.get(window, 'emitLocalProjectExit')());
}

function bodyWithText(text: string): string {
	return JSON.stringify({
		type: 'doc',
		content: [{ type: 'paragraph', content: [{ type: 'text', text }] }],
	});
}

test('creates by title, authors on a continuous surface and reopens the saved outline and bodies', async ({
	page,
}) => {
	let project = { ...original, chapters: original.chapters.slice(0, 1) };
	const bodies = new Map([[firstId, blank]]);
	const calls = await mockDesktop(page, ({ command, args }) => {
		switch (command) {
			case 'local_project_create':
			case 'local_project_open':
				return project;
			case 'local_project_chapter':
				return bodies.get(String(args?.id));
			case 'local_project_save': {
				const { chapters, edits } = args as SaveArgs;
				for (const { id, document } of edits) {
					bodies.set(id, document);
				}
				project = { ...project, chapters, commit: receipt.commit };
				return receipt;
			}
			case 'local_project_close':
				return;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	await showProjects(page);
	const { workspace, outline, editor, button } = ui(page);
	await expect(workspace.getByRole('heading', { name: 'Projects' })).toBeVisible();
	await button('New Project').click();
	await workspace.getByLabel('Project title').fill(' Draft Novel ');
	await button('Choose Parent Folder').click();
	await editor.click();
	await button('Heading').click();
	await button('Bold').click();
	await button('Italic').click();
	await page.keyboard.insertText('The Key');
	await expect(editor.locator('h2 strong em')).toHaveText('The Key');
	await button('Insert Page Break').click();
	await page.keyboard.insertText('After the break');
	await expect(editor.locator('p')).toHaveText('After the break');
	await button('Show Page Preview').click();
	const preview = workspace.getByRole('region', { name: 'Page preview', exact: true });
	await expect(preview.locator('.prosemirror-page')).toHaveCount(2);
	await expect(preview.locator('.prosemirror-page').nth(1)).toHaveText('After the break');
	await expect(preview.locator('.ProseMirror')).toHaveAttribute('contenteditable', 'false');

	await button('Add Chapter').click();
	await button('Rename Chapter').click();
	await workspace.getByLabel('Chapter title').fill('Prologue');
	await button('Apply Name').click();
	await button('Move Up').click();
	await expect(outline.getByRole('listitem')).toHaveText(['Prologue', 'First']);
	await button('Save').click();
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const create = calls.find(({ command }) => command === 'local_project_create');
	expect(create?.args).toEqual({ title: 'Draft Novel' });
	const saved = calls.find(({ command }) => command === 'local_project_save')?.args as SaveArgs;
	const newChapter = saved.chapters[0];
	expect(newChapter).toEqual({ id: expect.stringMatching(/^[a-f0-9]{32}$/), title: 'Prologue' });
	expect(saved.edits.map(({ id }) => id)).toEqual([firstId, newChapter.id]);
	const authored = JSON.parse(saved.edits[0].document);
	expect(authored.content.map(({ type }: { type: string }) => type)).toEqual([
		'heading',
		'pageEnd',
		'paragraph',
	]);

	await button('Close Project').click();
	await button('Open Project').click();
	await expect(outline.getByRole('listitem')).toHaveText(['Prologue', 'First']);
	await button('First').click();
	await expect(editor.locator('h2 strong em')).toHaveText('The Key');
	await expect(editor.locator('[data-authored-page-break]')).toHaveCount(1);
});

test('checks exactly the lost attempt, retains later edits and blocks writes after a refresh failure', async ({
	page,
}) => {
	const pendingSave = Promise.withResolvers<void>();
	const pendingCheck = Promise.withResolvers<void>();
	const calls = await mockDesktop(page, async ({ command }) => {
		switch (command) {
			case 'local_project_open':
				return original;
			case 'local_project_chapter':
				return blank;
			case 'local_project_save':
				await pendingSave.promise;
				throw new Error('Save reply lost');
			case 'local_project_check_save':
				await pendingCheck.promise;
				return { ...receipt, indexCurrent: false };
			case 'local_project_copy_saved':
				return true;
			case 'local_project_close':
			case 'local_project_finish_exit':
				return;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	await showProjects(page);
	const { workspace, outline, editor, button } = ui(page);
	await button('Open Project').click();
	await editor.fill('Captured text');
	await button('Save').click();
	await expect(button('Close Project')).toBeDisabled();
	await emitExit(page);
	await expect(workspace.getByRole('dialog')).toHaveCount(0);
	await editor.fill('Later first chapter text');
	await button('Second').click();
	await editor.fill('Later second chapter text');
	await button('Move Up').click();
	pendingSave.resolve();
	await expect(workspace.getByRole('alert')).toContainText('Save reply lost');
	await button('Check Save').click();
	await expect(button('Close Project')).toBeDisabled();
	await emitExit(page);
	await expect(workspace.getByRole('dialog')).toHaveCount(0);
	pendingCheck.resolve();
	await expect(workspace.getByRole('alert')).toContainText('Git staging index is out of date');
	const captured = calls.find(({ command }) => command === 'local_project_save')?.args as SaveArgs;
	expect(captured).toEqual({
		attempt: expect.any(String),
		baseCommit: original.commit,
		chapters: original.chapters,
		edits: [{ id: firstId, document: bodyWithText('Captured text') }],
	});
	expect(calls.find(({ command }) => command === 'local_project_check_save')?.args).toEqual({
		attempt: captured.attempt,
		baseCommit: captured.baseCommit,
	});
	await expect(outline.getByRole('listitem')).toHaveText(['Second', 'First']);
	await expect(editor).toHaveText('Later second chapter text');
	await button('First').click();
	await expect(editor).toHaveText('Later first chapter text');
	await expect(workspace.getByText('There are unsaved edits.')).toBeVisible();
	await expect(button('Save')).toBeDisabled();
	await button('Copy Saved Revision').click();
	await expect(workspace.getByText('Saved revision copied.', { exact: false })).toBeVisible();

	await page.getByRole('button', { name: 'Editor', exact: true }).click();
	await expect(workspace).toBeHidden();
	await emitExit(page);
	await button('Stay Open').click();
	await expect(editor).toHaveText('Later first chapter text');
	expect(
		calls.some(
			({ command }) => command === 'local_project_close' || command === 'local_project_finish_exit',
		),
	).toBe(false);
	await emitExit(page);
	await button('Discard Unsaved Edits').click();
	await expect
		.poll(() => calls.slice(-2).map(({ command }) => command))
		.toEqual(['local_project_close', 'local_project_finish_exit']);
});

test('saves only the bodies still dirty after acknowledging an earlier snapshot', async ({
	page,
}) => {
	const pending = Promise.withResolvers<void>();
	const captured: SaveArgs[] = [];
	await mockDesktop(page, async ({ command, args }) => {
		switch (command) {
			case 'local_project_open':
				return original;
			case 'local_project_chapter':
				return blank;
			case 'local_project_save':
				captured.push(args as SaveArgs);
				if (captured.length === 1) {
					await pending.promise;
				}
				return receipt;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	await showProjects(page);
	const { workspace, editor, button } = ui(page);
	await button('Open Project').click();
	await editor.fill('First revision');
	await button('Second').click();
	await editor.fill('Second chapter');
	await button('Save').click();
	await button('First').click();
	await editor.fill('Next revision');
	pending.resolve();
	await expect(workspace.getByText('There are unsaved edits.')).toBeVisible();
	await button('Save').click();
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	expect(captured[0].edits).toEqual([
		{ id: firstId, document: bodyWithText('First revision') },
		{ id: secondId, document: bodyWithText('Second chapter') },
	]);
	expect(captured[1].baseCommit).toBe(receipt.commit);
	expect(captured[1].edits).toEqual([{ id: firstId, document: bodyWithText('Next revision') }]);
});

test('ignores a late chapter read and keeps a refused draft open for an explicit retry', async ({
	page,
}) => {
	const pendingChapter = Promise.withResolvers<string>();
	let firstChapterReads = 0;
	let saves = 0;
	const calls = await mockDesktop(page, ({ command, args }) => {
		switch (command) {
			case 'local_project_open':
				return original;
			case 'local_project_chapter':
				if (args?.id === firstId) {
					firstChapterReads++;
					return firstChapterReads === 1 ? pendingChapter.promise : bodyWithText('Fresh response');
				}
				return blank;
			case 'local_project_save':
				saves++;
				if (saves === 1) {
					throw new Error('The visible chapter files changed outside the app.');
				}
				return receipt;
			case 'local_project_check_save':
				return null;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	await showProjects(page);
	const { workspace, editor, button } = ui(page);
	await button('Open Project').click();
	await expect(workspace.getByText('Loading chapter…')).toBeVisible();
	await button('Second').click();
	await editor.fill('Keep this text');
	pendingChapter.resolve(bodyWithText('Old response'));
	await button('Save').click();
	await expect(workspace.getByRole('alert')).toContainText('changed outside the app');
	await button('Close Project').click();
	await button('Stay Open').click();
	await expect(editor).toHaveText('Keep this text');
	await button('Check Save').click();
	await expect(workspace.getByText('The save did not commit.')).toBeVisible();
	expect(saves).toBe(1);
	await button('Save').click();
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [first, second] = calls
		.filter(({ command }) => command === 'local_project_save')
		.map(({ args }) => args as SaveArgs);
	expect(first.attempt).not.toBe(second.attempt);
	expect(second.edits).toEqual([{ id: secondId, document: bodyWithText('Keep this text') }]);
	await button('First').click();
	await expect(editor).toHaveText('Fresh response');
});
