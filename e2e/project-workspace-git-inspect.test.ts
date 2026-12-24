import { expect, test, type Page } from '@playwright/test';

const openCommand = 'project_save_trial_git_open';
const copyCommand = 'project_save_trial_git_copy';
const savedHeading = 'A: Harbor approach';
const passageAfterBreak = 'The next passage starts here.';
const savedOrder = ['Chapter Six', 'Chapter Five'];
const cleanMessage = 'Visible files match the saved revision.';

const chapterFive = {
	type: 'doc',
	content: [
		{ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: savedHeading }] },
		{
			type: 'paragraph',
			content: [{ type: 'text', text: 'The harbor lights came into view just before dawn.' }],
		},
		{ type: 'pageEnd' },
		{ type: 'paragraph', content: [{ type: 'text', text: passageAfterBreak }] },
	],
};

const chapterSix = {
	type: 'doc',
	content: [
		{ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'At the quay' }] },
		{
			type: 'paragraph',
			content: [{ type: 'text', text: 'The crew tied up before breakfast.' }],
		},
	],
};

type VisibleFileDifference = { path: string; kind: 'changed' | 'missing' | 'not-a-file' };

function savedRevision(differences: VisibleFileDifference[]) {
	return {
		commit: '0123456789abcdef0123456789abcdef01234567',
		outline: JSON.stringify(['chapter-six', 'chapter-five']),
		chapterFive: JSON.stringify(chapterFive),
		chapterSix: JSON.stringify(chapterSix),
		differences,
	};
}

type InvokeCall = { command: string; args: unknown };
type InvokeReply =
	| { result: ReturnType<typeof savedRevision> | boolean | null }
	| { error: string };

interface HandleInvoke {
	(call: InvokeCall): InvokeReply | Promise<InvokeReply>;
}

async function mockNativeTrial(page: Page, handle: HandleInvoke): Promise<InvokeCall[]> {
	const calls: InvokeCall[] = [];
	await page.exposeFunction('invokeProjectWorkspaceGitInspect', (call: InvokeCall) => {
		calls.push(call);
		return handle(call);
	});
	await page.addInitScript(() => {
		async function invoke(command: string, args: unknown) {
			const handle = Reflect.get(window, 'invokeProjectWorkspaceGitInspect') as HandleInvoke;
			const reply = await handle({ command, args });
			if ('error' in reply) {
				throw reply.error;
			}
			return reply.result;
		}
		Object.defineProperties(window, {
			__writersIdeProjectSaveTrial: { value: true },
			__writersIdeGitInspectTrial: { value: true },
			__TAURI_INTERNALS__: { value: { invoke } },
		});
	});
	return calls;
}

function gitControls(page: Page) {
	const workspace = page.getByRole('region', { name: 'Sample project', exact: true });
	const outline = workspace.getByRole('navigation', { name: 'Project outline', exact: true });
	const order = outline.getByRole('list', { name: 'Chapter order', exact: true });
	const authored = workspace.getByRole('region', { name: 'Authored chapter', exact: true });
	const preview = workspace.getByRole('region', { name: 'Page preview', exact: true });
	return {
		open: page.getByRole('button', { name: 'Open Git Sample', exact: true }),
		copy: page.getByRole('button', { name: 'Copy Saved Revision', exact: true }),
		save: page.getByRole('button', { name: 'Save Sample Project', exact: true }),
		chapters: order.getByRole('listitem'),
		authored: authored.getByLabel('Saved Chapter Five', { exact: true }),
		preview: preview.locator('.ProseMirror'),
		differences: page.getByRole('region', { name: 'Visible File Differences', exact: true }),
	};
}

async function expectSavedView({
	authored,
	chapters,
	preview,
	save,
}: ReturnType<typeof gitControls>) {
	await expect(chapters).toHaveText(savedOrder);
	await expect(authored).toHaveAttribute('contenteditable', 'false');
	await expect(authored.getByRole('heading', { name: savedHeading, exact: true })).toBeVisible();
	await expect(authored).toContainText(passageAfterBreak);
	await expect(preview).toHaveAttribute('contenteditable', 'false');
	await expect(preview.getByRole('heading', { name: savedHeading, exact: true })).toBeVisible();
	const pages = preview.locator('.prosemirror-page');
	await expect(pages).toHaveCount(2);
	await expect(pages.last()).toContainText(passageAfterBreak);
	await expect(save).toHaveCount(0);
}

test('opens a clean Git sample as a read-only saved revision', async ({ page }) => {
	const calls = await mockNativeTrial(page, ({ command }) => {
		if (command === openCommand) {
			return { result: savedRevision([]) };
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const controls = gitControls(page);
	await page.goto('/');
	await expect(controls.open).toBeEnabled();
	await expect(controls.chapters).toHaveCount(0);
	await expect(controls.authored).toHaveCount(0);
	expect(calls).toEqual([]);

	await controls.open.click();
	await expect(page.getByText(cleanMessage, { exact: true })).toBeVisible();
	await expect(controls.differences).toHaveCount(0);
	await expectSavedView(controls);
	expect(calls).toEqual([{ command: openCommand, args: {} }]);
});

test('reports an altered visible file and copies the saved revision without changing the view', async ({
	page,
}) => {
	const changedPath = 'chapters/chapter-five.json';
	const calls = await mockNativeTrial(page, ({ command }) => {
		if (command === openCommand) {
			return { result: savedRevision([{ path: changedPath, kind: 'changed' }]) };
		}
		if (command === copyCommand) {
			return { result: true };
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const controls = gitControls(page);
	const changedFile = controls.differences.getByText(changedPath);
	await page.goto('/');
	await controls.open.click();
	await expect(changedFile).toBeVisible();
	await expect(page.getByText(cleanMessage, { exact: true })).toHaveCount(0);
	await expectSavedView(controls);
	expect(calls).toEqual([{ command: openCommand, args: {} }]);

	await controls.copy.click();
	await expect(page.getByText('Saved revision copied.', { exact: true })).toBeVisible();
	await expect(changedFile).toBeVisible();
	await expectSavedView(controls);
	expect(calls).toEqual([
		{ command: openCommand, args: {} },
		{ command: copyCommand, args: {} },
	]);
});
