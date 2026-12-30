import { expect, test, type Locator, type Page } from '@playwright/test';
import {
	chooseFile,
	mockDesktop,
	openFile,
	type Call,
	type FileAction,
} from './fixtures/local-project';
import { placeCaretAtParagraphStart, selectTextRange } from './fixtures/pagination-selection';
import {
	chapters as historyChapters,
	mockProjectHistory,
	openingText,
	projectTitle,
} from './fixtures/local-project-history';
import { appShortcutModifier } from './fixtures/shortcut-modifier';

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

type SaveArgs = {
	attempt: string;
	baseCommit: string;
	chapters: { id: string; title: string }[];
	edits: { id: string; document: string }[];
	retiredChapterIds?: string[];
};

function ui(page: Page) {
	const workspace = page.getByRole('region', { name: 'Local project workspace' });
	const outline = page.getByRole('navigation', { name: 'Project outline' });
	return {
		workspace,
		outline,
		editor: workspace.getByRole('textbox', { name: 'Manuscript', exact: true }),
		chapterEditor: workspace.getByRole('textbox', { name: 'Chapter text', exact: true }),
		button: (name: string) =>
			workspace
				.getByRole('button', { name, exact: true })
				.or(outline.getByRole('button', { name, exact: true })),
	};
}

async function expectManuscript(page: Page): Promise<void> {
	const { workspace, chapterEditor } = ui(page);
	const section = workspace.getByRole('region', { name: 'Manuscript editor', exact: true });
	await expect(section.getByRole('heading')).toHaveCount(0);
	await expect(section.getByRole('textbox', { name: 'Manuscript', exact: true })).toBeEditable();
	await expect(chapterEditor).toHaveCount(0);
}

async function expectFileEnabled(page: Page, action: FileAction, enabled: boolean): Promise<void> {
	const item = await openFile(page, action);
	if (enabled) {
		await expect(item).toBeEnabled();
	} else {
		await expect(item).toBeDisabled();
	}
	await page.keyboard.press('Escape');
}

async function setPluginEnabled(page: Page, name: string, enabled: boolean): Promise<void> {
	const launcher = page.getByRole('button', { name: 'Settings', exact: true });
	await launcher.click();
	await page.getByRole('tab', { name: 'Plugins', exact: true }).click();
	const manager = page.getByRole('dialog', { name: 'Settings', exact: true });
	const action = `${enabled ? 'Enable' : 'Disable'} ${name}`;
	await manager.getByRole('button', { name: action, exact: true }).click();
	const review = manager.getByRole('group', { name: 'Review plugin change', exact: true });
	await review.getByRole('button', { name: 'Confirm change', exact: true }).click();
	const article = manager.getByRole('article', { name, exact: true });
	await expect(article.getByRole('status')).toHaveText(enabled ? 'Active' : 'Inactive');
	await manager.getByRole('button', { name: 'Close Settings', exact: true }).click();
	// The app restores focus and unmounts the dialog controls in the close event.
	const renderedControls = page
		.locator('dialog[aria-label="Settings"]')
		.getByText('Close Settings', { exact: true });
	await expect(renderedControls).toHaveCount(0);
	await expect(launcher).toBeFocused();
}

function emitExit(page: Page): Promise<void> {
	return page.evaluate(() => Reflect.get(window, 'emitLocalProjectExit')());
}

function emitFileAction(page: Page, action: string): Promise<void> {
	return page.evaluate((payload) => Reflect.get(window, 'emitNativeFileAction')(payload), action);
}

function fileAvailability(calls: Call[]) {
	const update = calls.findLast(({ command }) => command === 'local_project_file_menu_state');
	return update?.args?.availability;
}

function bodyWithText(text: string): string {
	return JSON.stringify({
		type: 'doc',
		content: [{ type: 'paragraph', content: [{ type: 'text', text }] }],
	});
}

async function pasteHtml(editor: Locator, html: string, text?: string): Promise<void> {
	await editor.evaluate(
		(target, payload) => {
			const clipboardData = new DataTransfer();
			clipboardData.setData('text/html', payload.html);
			if (payload.text !== undefined) {
				clipboardData.setData('text/plain', payload.text);
			}
			target.dispatchEvent(
				new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }),
			);
		},
		{ html, text },
	);
}

async function placeCaretAtTextEnd(element: Locator): Promise<void> {
	await element.evaluate(async (root) => {
		const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
		let text: Node | null = null;
		for (let node = walker.nextNode(); node; node = walker.nextNode()) {
			text = node;
		}
		const selection = window.getSelection();
		if (!(text instanceof Text) || !selection) {
			throw new Error('Expected selectable text');
		}
		const end = text.length;
		if (selection.isCollapsed && selection.anchorNode === text && selection.anchorOffset === end) {
			return;
		}
		await new Promise<void>((resolve) => {
			document.addEventListener('selectionchange', () => queueMicrotask(resolve), { once: true });
			selection.setBaseAndExtent(text, end, text, end);
		});
	});
}

async function collectClipboard(editor: Locator, action: 'copy' | 'cut') {
	return editor.evaluate((element, action) => {
		const data = new DataTransfer();
		const event = new ClipboardEvent(action, {
			clipboardData: data,
			bubbles: true,
			cancelable: true,
		});
		element.dispatchEvent(event);
		return { text: data.getData('text/plain'), html: data.getData('text/html') };
	}, action);
}

test('the built desktop route opens bounded Git Undo without trial flags', async ({ page }) => {
	const calls = await mockProjectHistory(page, { desktopDefaults: true });
	await page.goto('/');
	await expectFileEnabled(page, 'Update Project Files', false);
	await chooseFile(page, 'Open Project…');
	const { workspace, outline, chapterEditor } = ui(page);
	const editor = workspace.getByRole('textbox', { name: 'Paged chapter', exact: true });
	await expect(editor).toBeEditable();
	await expect(chapterEditor).toHaveCount(0);
	await expect(outline.getByRole('heading', { name: projectTitle })).toBeVisible();
	await expect(workspace.getByRole('heading')).toHaveCount(0);
	await expect(workspace.getByText(/Fixed-size pages|Project files are current/)).toHaveCount(0);
	await expect(workspace.getByRole('button', { name: /^(Undo|Redo) Revision$/ })).toHaveCount(0);
	await expect(page.locator('summary').filter({ hasText: /^Revision History$/ })).toBeVisible();
	await page.getByRole('button', { name: 'Settings', exact: true }).click();
	const settings = page.getByRole('dialog', { name: 'Settings' });
	await settings.getByRole('tab', { name: 'Plugins' }).click();
	await expect(
		settings.getByRole('article', { name: 'Revision History', exact: true }),
	).toBeVisible();
	await expect(settings.getByRole('article', { name: 'Insert Elements', exact: true })).toHaveCount(
		0,
	);
	await settings.getByRole('button', { name: 'Close Settings' }).click();
	await editor.focus();
	await placeCaretAtParagraphStart(editor, editor.getByText(openingText(1), { exact: true }));
	await page.keyboard.insertText('Kept on reopen. ');
	await chooseFile(page, 'Close Project');
	await expect(editor).toHaveCount(0);
	await chooseFile(page, 'Open Project…');
	await expect(
		editor.getByText(`Kept on reopen. ${openingText(1)}`, { exact: true }),
	).toBeVisible();
	const modifier = await appShortcutModifier(page);
	await editor.press(`${modifier}+z`);
	await expect(editor.getByText(openingText(1), { exact: true })).toBeVisible();
	const writes = calls.map(({ command }) => command);
	expect(writes).toContain('local_project_record_history');
	expect(writes).not.toContain('local_project_save_history');
	expect(writes).not.toContain('local_project_save');
	await editor.press(`${modifier}+Shift+z`);
	await expect(
		editor.getByText(`Kept on reopen. ${openingText(1)}`, { exact: true }),
	).toBeVisible();
	await chooseFile(page, 'Update Project Files');
	await expect(page.getByText('Project files updated.', { exact: true })).toBeVisible();
});

test('the desktop outline tracks scrolling and chapter progress without moving the caret', async ({
	page,
}) => {
	const calls = await mockProjectHistory(page, { desktopDefaults: true });
	await page.goto('/');
	await chooseFile(page, 'Open Project…');
	const { workspace, outline } = ui(page);
	const editor = workspace.getByRole('textbox', { name: 'Paged chapter', exact: true });
	const viewport = workspace.locator('.viewport.bounded');
	const chapterOne = outline.getByRole('button', { name: 'Chapter 1', exact: true });
	const chapterTwo = outline.getByRole('button', { name: 'Chapter 2', exact: true });
	const progress = outline.getByRole('progressbar', { name: 'Reading progress in Chapter 1' });
	await expect(chapterOne).toHaveAttribute('aria-current', 'true');
	await expect(progress).toHaveAttribute('value', '0');
	await editor.focus();
	await placeCaretAtParagraphStart(editor, editor.getByText(openingText(1), { exact: true }));
	const caret = () =>
		editor.evaluate((node) => {
			const selection = getSelection();
			return selection?.anchorNode && node.contains(selection.anchorNode)
				? { text: selection.anchorNode.textContent, offset: selection.anchorOffset }
				: null;
		});
	const before = await caret();
	expect(before).not.toBeNull();
	await expect(editor.locator(':scope > .prosemirror-page').nth(1)).toBeAttached();
	await viewport.evaluate((element) => (element.scrollTop = 350));
	await expect.poll(async () => Number(await progress.getAttribute('value'))).toBeGreaterThan(0);
	await viewport.evaluate((element) => (element.scrollTop = element.scrollHeight));
	const nextPage = editor.locator(`[data-chapter-start="${historyChapters[1].id}"]`);
	await expect(nextPage).toBeAttached();
	await nextPage.evaluate((element) => {
		const viewport = element.closest('.viewport')!;
		viewport.scrollTop +=
			element.getBoundingClientRect().top - viewport.getBoundingClientRect().top;
	});
	await expect(chapterTwo).toHaveAttribute('aria-current', 'true');
	await expect(chapterOne).not.toHaveAttribute('aria-current');
	await expect(
		outline.getByRole('progressbar', { name: 'Reading progress in Chapter 2' }),
	).toBeVisible();
	expect(await caret()).toEqual(before);
	await viewport.evaluate((element) => (element.scrollTop = 0));
	await expect(chapterOne).toHaveAttribute('aria-current', 'true');
	await expect(progress).toHaveAttribute('value', '0');
	expect(calls.some(({ command }) => command === 'local_project_record_history')).toBe(false);
});

test('creates by title, authors in the manuscript and reopens the saved outline and bodies', async ({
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
	await page.goto('/');
	const { workspace, outline, editor, button } = ui(page);
	const file = page.getByRole('button', { name: 'File', exact: true });
	await expect(file).toBeVisible();
	await expect(outline).toBeVisible();
	await expect(outline.getByRole('listitem')).toHaveCount(0);
	await expect(button('Add Chapter')).toHaveCount(0);
	const outlineNode = await outline.elementHandle();
	await expect(
		page.getByRole('main').getByRole('heading', { name: 'No project open' }),
	).toBeVisible();
	await expect(editor).toHaveCount(0);
	await file.click();
	const menu = page.getByRole('menu', { name: 'File' });
	const newProject = menu.getByRole('menuitem', { name: 'New Project…' });
	const openProject = menu.getByRole('menuitem', { name: 'Open Project…' });
	await expect(newProject).toBeFocused();
	await openProject.hover();
	await expect(openProject).toBeFocused();
	await expect(newProject).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
	await page.keyboard.press('Escape');
	await expectFileEnabled(page, 'Save Project', false);
	await file.press('ArrowDown');
	await expect(page.getByRole('menuitem', { name: 'New Project…' })).toBeFocused();
	await page.keyboard.press('Enter');
	const title = workspace.getByLabel('Project title');
	await expect(title).toBeFocused();
	await title.fill(' Draft Novel ');
	await button('Choose Parent Folder').click();
	await expectManuscript(page);
	await expect(outlineNode?.evaluate((node) => node.isConnected)).resolves.toBe(true);
	await expect(button('Open Manuscript Merge Trial')).toHaveCount(0);
	await expect(button('Open Incremental Manuscript Trial')).toHaveCount(0);
	await expect(button('Show Page Preview')).toHaveCount(0);
	await expectFileEnabled(page, 'New Project…', false);
	await expectFileEnabled(page, 'Open Project…', false);
	await editor.focus();
	await pasteHtml(editor, '<h2>The Key</h2><hr data-authored-page-break><p>After the break</p>');
	await expect(editor.locator('h2')).toHaveText('The Key');
	await expect(editor.locator('p')).toHaveText('After the break');

	await button('Add Chapter').click();
	await button('Rename Chapter').click();
	await outline.getByLabel('Chapter title').fill('Prologue');
	await button('Apply Name').click();
	await button('Move Up').click();
	await expect(outline.getByRole('listitem')).toHaveText(['Prologue', 'First']);
	await page.keyboard.insertText('Before the story');
	await expect(editor.getByText('Before the story', { exact: true })).toBeVisible();
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const create = calls.find(({ command }) => command === 'local_project_create');
	expect(create?.args).toEqual({ title: 'Draft Novel' });
	const saved = calls.find(({ command }) => command === 'local_project_save')?.args as SaveArgs;
	const newChapter = saved.chapters[0];
	expect(newChapter).toEqual({ id: expect.stringMatching(/^[a-f0-9]{32}$/), title: 'Prologue' });
	expect(saved.edits).toHaveLength(2);
	expect(saved.edits).toContainEqual({
		id: newChapter.id,
		document: bodyWithText('Before the story'),
	});
	const firstEdit = saved.edits.find(({ id }) => id === firstId);
	if (!firstEdit) {
		throw new Error('Expected the first chapter in the save capture');
	}
	const authored = JSON.parse(firstEdit.document);
	expect(authored.content.map(({ type }: { type: string }) => type)).toEqual([
		'heading',
		'pageEnd',
		'paragraph',
	]);

	await chooseFile(page, 'Close Project');
	await expect(
		page.getByRole('main').getByRole('heading', { name: 'No project open' }),
	).toBeVisible();
	await expect(editor).toHaveCount(0);
	await expect(outline).toBeVisible();
	await expect(outline.getByRole('listitem')).toHaveCount(0);
	await expect(button('Add Chapter')).toHaveCount(0);
	await expect(outlineNode?.evaluate((node) => node.isConnected)).resolves.toBe(true);
	await button('Open Project').click();
	await expectManuscript(page);
	await expect(outline.getByRole('listitem')).toHaveText(['Prologue', 'First']);
	await expect(outlineNode?.evaluate((node) => node.isConnected)).resolves.toBe(true);
	await expect(editor.locator('p')).toHaveText('Before the story');
	await button('First').click();
	await expect(editor.locator('h2')).toHaveText('The Key');
	await expect(editor.getByText('After the break', { exact: true })).toBeVisible();
	await expect(editor.locator('[data-authored-page-break]')).toHaveCount(1);
	await expect(button('Open Manuscript Merge Trial')).toHaveCount(0);
});

test('Project Outline can be toggled without opening a project', async ({ page }) => {
	const calls = await mockDesktop(page, ({ command }) => {
		throw new Error(`Unexpected command: ${command}`);
	});
	await page.goto('/');
	const { outline, workspace } = ui(page);
	const empty = workspace.getByRole('heading', { name: 'No project open' });
	await expect(outline).toBeVisible();
	await setPluginEnabled(page, 'Project Outline', false);
	await expect(outline).toHaveCount(0);
	await expect(empty).toBeVisible();
	await setPluginEnabled(page, 'Project Outline', true);
	await expect(outline).toBeVisible();
	await expect(outline.getByRole('listitem')).toHaveCount(0);
	await expect(empty).toBeVisible();
	expect(calls).toEqual([]);
});

test('Project Outline docks independently and its Project menu keeps the existing guards', async ({
	page,
}) => {
	const calls = await mockDesktop(page, ({ command }) => {
		switch (command) {
			case 'local_project_open':
				return original;
			case 'local_project_chapter':
				return blank;
			case 'local_project_close':
				return;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	await page.goto('/');
	const { workspace, outline, editor, button } = ui(page);
	const project = outline.getByRole('button', { name: 'Project', exact: true });
	const menu = page.getByRole('menu', { name: 'Project', exact: true });
	const open = menu.getByRole('menuitem', { name: 'Open Project…', exact: true });
	const close = menu.getByRole('menuitem', { name: 'Close Project', exact: true });
	await expect(outline.getByText('No project loaded', { exact: true })).toBeVisible();
	await expect(page.getByRole('button', { name: 'File', exact: true })).toBeVisible();
	await project.click();
	await expect(close).toBeDisabled();
	await open.click();
	await expectManuscript(page);
	await expect(outline.getByText('No project loaded', { exact: true })).toHaveCount(0);
	await expect(outline.getByRole('listitem')).toHaveText(['First', 'Second']);
	await editor.fill('Unsaved draft');
	await button('Rename Chapter').click();
	await outline.getByLabel('Chapter title').fill('Unapplied name');
	const editorNode = await editor.elementHandle();
	const left = page.locator('[data-dock="INLINE_START"]');
	const right = page.locator('[data-dock="INLINE_END"]');
	const grip = left.getByRole('button', { name: 'Drag Project Outline', exact: true });
	await dragToolbarToGap(page, grip, right.locator('.dock-gap'));
	const movedOutline = right.getByRole('navigation', { name: 'Project outline' });
	await expect(movedOutline).toBeVisible();
	await expect(movedOutline.getByLabel('Chapter title')).toHaveValue('Unapplied name');
	await button('Cancel Rename').click();
	await expect(editorNode?.evaluate((node) => node.isConnected)).resolves.toBe(true);
	await editor.press('ControlOrMeta+z');
	await expect(editor).toHaveText('');
	await editor.press('ControlOrMeta+Shift+z');
	await expect(editor).toHaveText('Unsaved draft');
	await project.click();
	await expect(open).toBeDisabled();
	await close.click();
	await expect(workspace.getByRole('dialog', { name: 'Unsaved edits' })).toBeVisible();
	expect(calls.filter(({ command }) => command === 'local_project_close')).toHaveLength(0);
	await button('Stay Open').click();
	await expect(editor).toHaveText('Unsaved draft');
	await project.click();
	await close.click();
	await button('Discard Unsaved Edits').click();
	await expect(movedOutline.getByText('No project loaded', { exact: true })).toBeVisible();
	expect(calls.filter(({ command }) => command === 'local_project_close')).toHaveLength(1);
	const bottom = page.locator('[data-dock="WINDOW_BLOCK_END"]');
	const movedGrip = right.getByRole('button', { name: 'Drag Project Outline', exact: true });
	await dragToolbarToGap(page, movedGrip, bottom.locator('.dock-gap'));
	const bottomOutline = bottom.getByRole('navigation', { name: 'Project outline' });
	await expect(bottomOutline.getByText('No project loaded', { exact: true })).toBeAttached();
	await project.click();
	await open.click();
	await expect(bottomOutline.getByRole('listitem')).toHaveText(['First', 'Second']);
});

test('moves File without remounting the editor and restores it if removed', async ({ page }) => {
	const calls = await mockDesktop(page, ({ command }) => {
		switch (command) {
			case 'local_project_open':
				return original;
			case 'local_project_chapter':
				return blank;
			case 'local_project_save':
				return receipt;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	await page.goto('/');
	const { workspace, editor, button } = ui(page);
	await expect(page.getByRole('button', { name: 'Projects', exact: true })).toHaveCount(0);
	await expect(page.locator('.editor-host')).toHaveCount(0);
	await button('Open Project').click();
	const projectName = workspace.getByRole('heading', { name: original.title, exact: true });
	await expect(projectName).toBeVisible();
	const writing = workspace.getByRole('region', { name: 'Manuscript editor' });
	await expect(writing.getByRole('heading')).toHaveCount(0);
	for (const label of [
		'Paragraph',
		'Heading',
		'Insert Page Break',
		'Use wide pages',
		'Copy Saved Revision',
	]) {
		await expect(button(label)).toHaveCount(0);
	}
	const writingSize = await writing.boundingBox();
	const editableSize = await editor.boundingBox();
	if (!writingSize || !editableSize) {
		throw new Error('Expected an editable manuscript surface');
	}
	expect(editableSize.width).toBeGreaterThanOrEqual(writingSize.width - 2);
	expect(editableSize.height).toBeGreaterThanOrEqual(writingSize.height - 2);

	await editor.click();
	await page.keyboard.insertText('Draft survives the move');
	await setPluginEnabled(page, 'Project Outline', false);
	await expect(projectName).toBeVisible();
	await expect(workspace.getByText('There are unsaved edits.')).toBeVisible();
	const editorNode = await editor.elementHandle();

	const top = page.locator('[data-dock="WINDOW_BLOCK_START"]');
	const right = page.locator('[data-dock="INLINE_END"]');
	const grip = top.getByRole('button', { name: 'Drag File', exact: true });
	await dragToolbarToGap(page, grip, right.locator('.dock-gap'));
	await expect(right.getByRole('button', { name: 'File', exact: true })).toBeVisible();
	await expect(projectName).toBeVisible();
	await expect(editorNode?.evaluate((node) => node.isConnected)).resolves.toBe(true);
	await editor.press('ControlOrMeta+z');
	await expect(editor).toHaveText('');
	await editor.press('ControlOrMeta+Shift+z');
	await expect(editor).toHaveText('Draft survives the move');
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	expect(savedCaptures(calls)).toHaveLength(1);

	await right.getByRole('button', { name: 'Remove item', exact: true }).click();
	await button('Restore File Toolbar').click();
	await expect(top.getByRole('button', { name: 'File', exact: true })).toBeVisible();
	await expect(projectName).toBeVisible();
});

async function dragToolbarToGap(page: Page, grip: Locator, gap: Locator): Promise<void> {
	await expect(grip).toBeVisible();
	const source = await grip.boundingBox();
	if (!source) {
		throw new Error('Expected a toolbar grip');
	}
	const x = source.x + source.width / 2;
	const y = source.y + source.height / 2;
	await page.mouse.move(x, y);
	await page.mouse.down();
	await page.mouse.move(x + 8, y + 8, { steps: 4 });
	await expect(gap).toBeVisible();
	const target = await gap.boundingBox();
	if (!target) {
		throw new Error('Expected an active dock gap');
	}
	await page.mouse.move(target.x + target.width / 2, target.y + target.height / 2, { steps: 20 });
	await page.mouse.up();
	await expect(page.locator('[data-dock-dragging="true"]')).toHaveCount(0);
	// The drag sensor suppresses document clicks for 50 ms after release.
	await page.waitForTimeout(60);
}

test('uses the in-window File toolbar and shortcuts if native setup fails', async ({ page }) => {
	const calls = await mockDesktop(
		page,
		({ command }) => {
			switch (command) {
				case 'local_project_open':
					return original;
				case 'local_project_chapter':
					return blank;
				default:
					throw new Error(`Unavailable: ${command}`);
			}
		},
		{ nativeFileMenu: true },
	);
	await page.goto('/');
	await expect(page.getByRole('button', { name: 'File', exact: true })).toBeVisible();
	const modifier = await appShortcutModifier(page);
	await page.keyboard.press(`${modifier}+o`);
	await expectManuscript(page);
	expect(calls.filter(({ command }) => command === 'local_project_open')).toHaveLength(1);
});

test('the legacy chapter editor flag keeps the read-only page preview', async ({ page }) => {
	await mockDesktop(
		page,
		({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return original;
				case 'local_project_chapter':
					return args?.id === firstId ? secondBody : blank;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ chapterEditor: true },
	);
	await page.goto('/');
	const { workspace, editor, chapterEditor, button } = ui(page);
	await chooseFile(page, 'Open Project…');
	await expect(chapterEditor.locator('em')).toHaveText('Second chapter');
	await expect(editor).toHaveCount(0);
	await expect(button('Open Incremental Manuscript Trial')).toHaveCount(0);
	await expect(button('Open Manuscript Merge Trial')).toHaveCount(0);
	await button('Show Page Preview').click();
	const preview = workspace.getByRole('region', { name: 'Page preview', exact: true });
	await expect(preview.locator('.prosemirror-page')).toHaveCount(2);
	await expect(preview.locator('.prosemirror-page').nth(1)).toHaveText('After the break');
	await expect(preview.locator('.ProseMirror')).toHaveAttribute('contenteditable', 'false');
});

test('New, Open, and Close shortcuts obey project and discard guards', async ({ page }) => {
	const calls = await mockDesktop(page, ({ command }) => {
		switch (command) {
			case 'local_project_open':
				return original;
			case 'local_project_chapter':
				return blank;
			case 'local_project_close':
				return;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	await page.goto('/');
	const { workspace, editor, button } = ui(page);
	await expect(page.getByRole('button', { name: 'File', exact: true })).toBeVisible();
	const modifier = await appShortcutModifier(page);
	await page.keyboard.press(`${modifier}+n`);
	const title = workspace.getByLabel('Project title');
	await expect(title).toBeFocused();
	await page.keyboard.press(`${modifier}+o`);
	expect(calls).toEqual([]);
	await button('Cancel').click();
	await page.keyboard.press(`${modifier}+o`);
	await expect(editor).toBeEditable();
	await editor.locator('p').click();
	await page.keyboard.insertText('Keep this draft');
	await editor.press(`${modifier}+n`);
	await editor.press(`${modifier}+o`);
	await expect(title).toHaveCount(0);
	expect(calls.map(({ command }) => command)).toEqual([
		'local_project_open',
		'local_project_chapter',
	]);

	await editor.press(`${modifier}+k`);
	const dialog = workspace.getByRole('dialog', { name: 'Unsaved edits' });
	await expect(dialog).toBeVisible();
	await button('Stay Open').click();
	await expect(editor).toHaveText('Keep this draft');
	expect(calls.some(({ command }) => command === 'local_project_close')).toBe(false);
	await editor.press(`${modifier}+k`);
	await button('Discard Unsaved Edits').click();
	await expect(editor).toHaveCount(0);
	expect(calls.at(-1)?.command).toBe('local_project_close');
});

test('the legacy editor still supports toggling Insert Elements without losing Undo and Save', async ({
	page,
}) => {
	const calls = await mockDesktop(
		page,
		({ command }) => {
			switch (command) {
				case 'local_project_open':
					return original;
				case 'local_project_chapter':
					return blank;
				case 'local_project_save':
					return receipt;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ chapterEditor: true },
	);
	await page.goto('/');
	const { workspace, chapterEditor: editor, outline, button } = ui(page);
	await chooseFile(page, 'Open Project…');
	await editor.locator('p').click();
	await page.keyboard.insertText('Draft heading');
	await button('Heading').click();
	await expect(editor.locator('h2')).toHaveText('Draft heading');
	await button('Paragraph').click();
	await expect(editor.locator('p')).toHaveText('Draft heading');
	const toolbar = workspace.getByRole('group', { name: 'Insert Elements' });
	await setPluginEnabled(page, 'Insert Elements', false);
	await expect(toolbar).toHaveCount(0);
	await expect(outline).toBeVisible();
	await editor.press('ControlOrMeta+z');
	await expect(editor.locator('h2')).toHaveText('Draft heading');
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	expect(savedCaptures(calls)[0].edits[0].document).toContain('Draft heading');
	await setPluginEnabled(page, 'Insert Elements', true);
	await expect(toolbar).toBeVisible();
	await expect(editor.locator('h2')).toHaveText('Draft heading');
});

test('disabling Project Outline leaves the same manuscript editor, Undo, and Save available', async ({
	page,
}) => {
	const calls = await mockDesktop(page, ({ command }) => {
		switch (command) {
			case 'local_project_open':
				return original;
			case 'local_project_chapter':
				return blank;
			case 'local_project_save':
				return receipt;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	await page.goto('/');
	const { workspace, outline, editor, button } = ui(page);
	await chooseFile(page, 'Open Project…');
	await expect(button('First')).toHaveAttribute('aria-current', 'true');
	await editor.evaluate((element) => Reflect.set(element, 'outlineTestMount', true));
	await editor.focus();
	await page.keyboard.insertText('Draft survives');
	await button('Rename Chapter').click();
	await outline.getByLabel('Chapter title').fill('Unapplied name');
	await setPluginEnabled(page, 'Project Outline', false);
	await expect(outline).toHaveCount(0);
	await expect(editor).toHaveText('Draft survives');
	expect(await editor.evaluate((element) => Reflect.get(element, 'outlineTestMount'))).toBe(true);
	await editor.press('ControlOrMeta+z');
	await expect(editor.locator('p')).toBeEmpty();
	await editor.press('ControlOrMeta+Shift+z');
	await expect(editor).toHaveText('Draft survives');
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [capture] = savedCaptures(calls);
	expect(capture.chapters).toEqual(original.chapters);
	expect(capture.edits).toEqual([{ id: firstId, document: bodyWithText('Draft survives') }]);
	await setPluginEnabled(page, 'Project Outline', true);
	await expect(outline.getByRole('listitem')).toHaveText(['First', 'Second']);
	await expect(button('First')).toHaveAttribute('aria-current', 'true');
	await expect(outline.getByLabel('Chapter title')).toHaveCount(0);
	expect(chapterReads(calls)).toEqual([firstId]);
	await button('Second').click();
	await expect(button('Second')).toHaveAttribute('aria-current', 'true');
});

test('macOS File actions share project guards and the native menu owns the save shortcut', async ({
	page,
}) => {
	const pendingSave = Promise.withResolvers<void>();
	let body = blank;
	let project = original;
	const calls = await mockDesktop(
		page,
		async ({ command, args }) => {
			switch (command) {
				case 'local_project_file_menu_state':
				case 'local_project_close':
					return;
				case 'local_project_create':
				case 'local_project_open':
					return project;
				case 'local_project_chapter':
					return body;
				case 'local_project_save': {
					const capture = args as SaveArgs;
					await pendingSave.promise;
					body = capture.edits[0].document;
					project = { ...project, commit: receipt.commit };
					return receipt;
				}
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ nativeFileMenu: true },
	);
	await page.goto('/');
	const { workspace, editor, button } = ui(page);
	await expect
		.poll(() => fileAvailability(calls))
		.toEqual({ pick: true, save: false, close: false });
	await expect(page.getByRole('button', { name: 'File', exact: true })).toHaveCount(0);
	await expect(button('Open Project')).toBeVisible();
	await page.evaluate(() => Reflect.get(window, 'emitNativeSettings')());
	const settings = page.getByRole('dialog', { name: 'Settings', exact: true });
	const general = settings.getByRole('tab', { name: 'General', exact: true });
	await expect(general).toBeFocused();
	await general.press('ArrowRight');
	await expect(settings.getByRole('tab', { name: 'Plugins', exact: true })).toHaveAttribute(
		'aria-selected',
		'true',
	);
	await expect(
		settings.getByRole('heading', { name: 'Plugin manager', exact: true }),
	).toBeVisible();
	await page.keyboard.press('Escape');
	await expect(settings).not.toBeVisible();
	const modifier = await appShortcutModifier(page);
	await page.keyboard.press(`${modifier}+n`);
	await page.keyboard.press(`${modifier}+o`);
	await expect(workspace.getByLabel('Project title')).toHaveCount(0);
	expect(calls.some(({ command }) => command === 'local_project_open')).toBe(false);
	await emitFileAction(page, 'not-a-project-action');
	await emitFileAction(page, 'save');
	await emitFileAction(page, 'new');
	const title = workspace.getByLabel('Project title');
	await expect(title).toBeFocused();
	await expect
		.poll(() => fileAvailability(calls))
		.toEqual({ pick: false, save: false, close: false });
	await title.fill(project.title);
	await button('Choose Parent Folder').click();
	await editor.locator('p').click();
	await page.keyboard.insertText('Saved by the native menu');
	await expect
		.poll(() => fileAvailability(calls))
		.toEqual({ pick: false, save: true, close: true });

	await emitFileAction(page, 'open');
	await editor.press(`${modifier}+k`);
	await expect(workspace.getByRole('dialog')).toHaveCount(0);
	await editor.press(`${modifier}+s`);
	expect(calls.map(({ command }) => command)).not.toContain('local_project_open');
	expect(savedCaptures(calls)).toHaveLength(0);
	// The real menu accelerator delivers the same event as choosing Save Project.
	await emitFileAction(page, 'save');
	await expect(workspace.getByText('Saving…', { exact: true })).toBeVisible();
	await expect
		.poll(() => fileAvailability(calls))
		.toEqual({ pick: false, save: false, close: false });
	await emitFileAction(page, 'save');
	await emitFileAction(page, 'close');
	await expect(workspace.getByRole('dialog')).toHaveCount(0);
	expect(savedCaptures(calls)).toHaveLength(1);
	pendingSave.resolve();
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();

	await editor.press('ControlOrMeta+a');
	await page.keyboard.insertText('Later draft');
	await emitFileAction(page, 'close');
	await expect(workspace.getByRole('dialog')).toBeVisible();
	await button('Stay Open').click();
	await expect(editor).toHaveText('Later draft');
	await emitFileAction(page, 'close');
	await button('Discard Unsaved Edits').click();
	await expect
		.poll(() => fileAvailability(calls))
		.toEqual({ pick: true, save: false, close: false });
	await emitFileAction(page, 'open');
	await expect(editor).toHaveText('Saved by the native menu');
});

test('the legacy chapter editor checks exactly the lost attempt, retains later edits and blocks writes after a refresh failure', async ({
	page,
}) => {
	const pendingSave = Promise.withResolvers<void>();
	const pendingCheck = Promise.withResolvers<void>();
	const calls = await mockDesktop(
		page,
		async ({ command }) => {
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
				case 'local_project_close':
				case 'local_project_finish_exit':
					return;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ chapterEditor: true },
	);
	await page.goto('/');
	const { workspace, outline, chapterEditor: editor, button } = ui(page);
	await chooseFile(page, 'Open Project…');
	const modifier = await appShortcutModifier(page);
	await editor.fill('Captured text');
	await editor.press(`${modifier}+s`);
	await expect(editor).toBeFocused();
	await expect(workspace.getByText('Saving…', { exact: true })).toBeVisible();
	await editor.press(`${modifier}+s`);
	await expectFileEnabled(page, 'Close Project', false);
	await emitExit(page);
	await expect(workspace.getByRole('dialog')).toHaveCount(0);
	await editor.fill('Later first chapter text');
	await button('Second').click();
	await editor.fill('Later second chapter text');
	await button('Move Up').click();
	pendingSave.resolve();
	await expect(workspace.getByRole('alert')).toContainText('Save reply lost');
	await editor.press(`${modifier}+s`);
	await expectFileEnabled(page, 'Save Project', false);
	await button('Check Save').click();
	await expectFileEnabled(page, 'Close Project', false);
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
	await expectFileEnabled(page, 'Save Project', false);
	await editor.press(`${modifier}+s`);
	expect(savedCaptures(calls)).toHaveLength(1);
	await expect(button('Copy Saved Revision')).toHaveCount(0);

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
	await page.goto('/');
	const { workspace, editor, button } = ui(page);
	await chooseFile(page, 'Open Project…');
	const paragraphs = editor.locator('p');
	await paragraphs.click();
	await page.keyboard.insertText('First revision');
	await button('Second').click();
	await expect(paragraphs).toHaveText(['First revision', '']);
	await page.keyboard.insertText('Second chapter');
	await expect(paragraphs).toHaveText(['First revision', 'Second chapter']);
	await chooseFile(page, 'Save Project');
	await expect.poll(() => captured.length).toBe(1);
	await editor.focus();
	await paragraphs.first().selectText();
	await page.keyboard.insertText('Next revision');
	await expect(paragraphs).toHaveText(['Next revision', 'Second chapter']);
	pending.resolve();
	await expect(workspace.getByText('There are unsaved edits.')).toBeVisible();
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	expect(captured[0].edits).toEqual([
		{ id: firstId, document: bodyWithText('First revision') },
		{ id: secondId, document: bodyWithText('Second chapter') },
	]);
	expect(captured[1].baseCommit).toBe(receipt.commit);
	expect(captured[1].edits).toEqual([{ id: firstId, document: bodyWithText('Next revision') }]);
});

test('the legacy chapter editor ignores a late chapter read and keeps a refused draft open for an explicit retry', async ({
	page,
}) => {
	const pendingChapter = Promise.withResolvers<string>();
	let firstChapterReads = 0;
	let saves = 0;
	const calls = await mockDesktop(
		page,
		({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return original;
				case 'local_project_chapter':
					if (args?.id === firstId) {
						firstChapterReads++;
						return firstChapterReads === 1
							? pendingChapter.promise
							: bodyWithText('Fresh response');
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
		},
		{ chapterEditor: true },
	);
	await page.goto('/');
	const { workspace, chapterEditor: editor, button } = ui(page);
	await chooseFile(page, 'Open Project…');
	await expect(workspace.getByText('Loading chapter…')).toBeVisible();
	await button('Second').click();
	await editor.fill('Keep this text');
	pendingChapter.resolve(bodyWithText('Old response'));
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByRole('alert')).toContainText('changed outside the app');
	await chooseFile(page, 'Close Project');
	await button('Stay Open').click();
	await expect(editor).toHaveText('Keep this text');
	await button('Check Save').click();
	await expect(workspace.getByText('The save did not commit.')).toBeVisible();
	expect(saves).toBe(1);
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [first, second] = calls
		.filter(({ command }) => command === 'local_project_save')
		.map(({ args }) => args as SaveArgs);
	expect(first.attempt).not.toBe(second.attempt);
	expect(second.edits).toEqual([{ id: secondId, document: bodyWithText('Keep this text') }]);
	await button('First').click();
	await expect(editor).toHaveText('Fresh response');
});

const beforeMerge = {
	type: 'paragraph',
	content: [{ type: 'text', marks: [{ type: 'bold' }], text: 'First chapter' }],
};
const afterBoundary = {
	type: 'paragraph',
	content: [{ type: 'text', marks: [{ type: 'italic' }], text: 'Second chapter' }],
};
const explicitBreak = { type: 'pageEnd' };
const tail = { type: 'paragraph', content: [{ type: 'text', text: 'After the break' }] };
const firstBody = JSON.stringify({ type: 'doc', content: [beforeMerge] });
const secondBody = JSON.stringify({ type: 'doc', content: [afterBoundary, explicitBreak, tail] });
const mergedBody = { type: 'doc', content: [beforeMerge, afterBoundary, explicitBreak, tail] };

function writingGeometry(surface: Locator) {
	return surface.evaluate((element) => {
		const { width } = element.getBoundingClientRect();
		const style = getComputedStyle(element);
		return {
			width,
			paddingInline: style.paddingInlineStart,
			paddingBlock: style.paddingBlockStart,
			lineHeight: style.lineHeight,
			fontFamily: style.fontFamily,
		};
	});
}

test('development pagination trial saves a formatted paste across loaded chapters only', async ({
	page,
}, testInfo) => {
	test.skip(!testInfo.config.metadata.manuscriptPaginationTrial, 'Requires the development server');
	const thirdId = '33333333333333333333333333333333';
	const third = { id: thirdId, title: 'Unread' };
	let project = { ...original, chapters: [...original.chapters, third] };
	const longText = 'Harbor boats cross the still water each morning. '.repeat(115);
	const bodies = new Map([
		[firstId, bodyWithText(longText)],
		[secondId, secondBody],
		[thirdId, bodyWithText('Unchanged unread body')],
	]);
	const calls = await mockDesktop(
		page,
		({ command, args }) => {
			switch (command) {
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
					return true;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ manuscriptPaginationTrial: true },
	);
	await page.goto('/');
	await chooseFile(page, 'Open Project…');
	const { editor, button } = ui(page);
	const gaps = editor.locator('[data-stacked-page-gap]');
	await expect(page.locator('[data-pagination-trial]')).toHaveAttribute(
		'data-pagination-trial',
		'ready',
	);
	await expect(gaps.first()).toBeVisible();
	const sample = await page.context().newPage();
	await sample.goto('/');
	const paper = sample.locator('.editor-host .prosemirror-page').first();
	await expect(paper).toBeVisible();
	const originalGeometry = await writingGeometry(paper);
	await sample.close();
	await expect.poll(() => writingGeometry(editor)).toEqual(originalGeometry);
	const beforeResize = await gaps.count();
	await page.setViewportSize({ width: 690, height: 640 });
	await expect(gaps).toHaveCount(beforeResize);
	await expect.poll(() => writingGeometry(editor)).toEqual(originalGeometry);
	await page.setViewportSize({ width: 1280, height: 900 });

	await editor.focus();
	await editor.locator('p').evaluate((paragraph) => {
		const selection = window.getSelection();
		selection?.selectAllChildren(paragraph);
		selection?.collapseToEnd();
	});
	await page.keyboard.press('Delete');
	await expect(page.getByRole('alert')).toContainText('Load the adjacent chapter');
	await expect(editor).toHaveText(longText.trim());
	await pasteHtml(editor, '<p><strong>CHECK</strong></p>');
	await expect(editor.locator('strong')).toHaveText('CHECK');
	const initialReads = calls.filter(({ command }) => command === 'local_project_chapter');
	expect(initialReads.map(({ args }) => args?.id)).toEqual([firstId]);

	await button('Second').click();
	await expect(editor.locator('em')).toHaveText('Second chapter');
	await expect(page.locator('[data-pagination-trial]')).toHaveAttribute(
		'data-pagination-trial',
		'ready',
	);
	await editor.evaluate(async (element) => {
		const from = element.querySelector('strong')?.firstChild;
		const to = element.querySelector('em')?.firstChild;
		if (!from || !to) {
			throw new Error('Missing chapter selection endpoints');
		}
		window.getSelection()?.setBaseAndExtent(from, 0, to, 6);
		await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
	});
	await expect
		.poll(() => editor.evaluate(() => window.getSelection()?.toString()))
		.toMatch(/CHECK\s*Second/);
	await pasteHtml(editor, '<p><strong>Joined</strong></p>');
	await expect(editor.locator('strong')).toHaveText('Joined');
	await expect(button('Second')).toHaveCount(0);
	await chooseFile(page, 'Save Project');
	await expect.poll(() => savedCaptures(calls).length).toBe(1);
	const [capture] = savedCaptures(calls);
	expect(capture.chapters).toEqual([original.chapters[0], third]);
	expect(capture.retiredChapterIds).toEqual([secondId]);
	expect(capture.edits).toHaveLength(1);
	expect(capture.edits[0].id).toBe(firstId);
	expect(JSON.parse(capture.edits[0].document)).toEqual({
		type: 'doc',
		content: [
			{
				type: 'paragraph',
				content: [
					{ type: 'text', text: longText },
					{ type: 'text', marks: [{ type: 'bold' }], text: 'Joined' },
					{ type: 'text', marks: [{ type: 'italic' }], text: ' chapter' },
				],
			},
			explicitBreak,
			tail,
		],
	});
	const reads = calls.filter(({ command }) => command === 'local_project_chapter');
	expect(reads.map(({ args }) => args?.id)).toEqual([firstId, secondId]);
	await expect(page.locator('[data-pagination-trial]')).toHaveAttribute(
		'data-pagination-trial',
		'ready',
	);
	await expect(
		editor.locator('hr[data-authored-page-break] + [data-stacked-page-gap]'),
	).toBeVisible();
	await chooseFile(page, 'Close Project');
	await chooseFile(page, 'Open Project…');
	await expect(editor.locator('strong')).toHaveText('Joined');
	await expect(button('Unread')).toBeVisible();
	await expect(page.locator('[data-pagination-trial]')).toHaveAttribute(
		'data-pagination-trial',
		'ready',
	);
	await page.addStyleTag({
		content: '.pagination-stage .prosemirror-page { height: 1px !important; }',
	});
	await editor.locator('p').last().click();
	await page.keyboard.press('End');
	await page.keyboard.insertText('!');
	await expect(page.locator('[data-pagination-trial]')).toHaveAttribute(
		'data-pagination-trial',
		'failed',
	);
	await chooseFile(page, 'Save Project');
	await expect.poll(() => savedCaptures(calls).length).toBe(2);
	const [, afterFailure] = savedCaptures(calls);
	const expected = JSON.parse(capture.edits[0].document);
	expected.content[2].content[0].text = 'After the break!';
	expect(JSON.parse(afterFailure.edits[0].document)).toEqual(expected);
});

test('development pagination trial uses original pages and Basic Menu for one chapter', async ({
	page,
}, testInfo) => {
	test.skip(!testInfo.config.metadata.manuscriptPaginationTrial, 'Requires the development server');
	const long = 'Early boats travel past the harbor wall and into open water. '.repeat(125).trim();
	const first = { type: 'paragraph', content: [{ type: 'text', text: 'Format me' }] };
	const longParagraph = { type: 'paragraph', content: [{ type: 'text', text: long }] };
	let project = original;
	let body = JSON.stringify({ type: 'doc', content: [first, explicitBreak, longParagraph, tail] });
	const calls = await mockDesktop(
		page,
		({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return project;
				case 'local_project_chapter':
					return args?.id === firstId ? body : secondBody;
				case 'local_project_save': {
					const { edits } = args as SaveArgs;
					body = edits[0].document;
					project = { ...project, commit: receipt.commit };
					return receipt;
				}
				case 'local_project_close':
					return;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ pagedChapterTrial: true },
	);
	await page.goto('/');
	await chooseFile(page, 'Open Project…');
	const editor = page.getByRole('textbox', { name: 'Paged chapter', exact: true });
	const papers = editor.locator(':scope > .prosemirror-page');
	await expect(papers.first().locator('.prosemirror-page-end')).toBeAttached();
	await expect(papers.nth(1)).toContainText('Early boats');

	const firstPage = papers.first();
	const firstParagraph = firstPage.locator('p').first();
	await editor.focus();
	await firstParagraph.evaluate(async (paragraph) => {
		const text = paragraph.firstChild;
		if (!text) {
			throw new Error('Expected the opening text');
		}
		window.getSelection()?.collapse(text, 'Format '.length);
		await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
	});
	await page.keyboard.press('Enter');
	await expect(firstPage.locator('p')).toHaveText(['Format', 'me']);
	await page.keyboard.press('Backspace');
	await expect(firstPage.locator('p')).toHaveText(['Format me']);
	await expect(page.getByRole('alert')).toHaveCount(0);
	await firstParagraph.evaluate(async (paragraph) => {
		const selection = window.getSelection();
		selection?.selectAllChildren(paragraph);
		selection?.collapseToEnd();
		await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
	});
	await page.keyboard.press('Enter');
	await expect(firstPage.locator('p')).toHaveText(['Format me', '']);
	await page.keyboard.press('Backspace');
	await expect(firstPage.locator('p')).toHaveText(['Format me']);
	await expect(page.getByRole('alert')).toHaveCount(0);

	const workspace = page.getByRole('region', { name: 'Local project workspace' });
	const viewport = workspace.locator('.viewport');
	const pane = await workspace.boundingBox();
	const scrollArea = await viewport.boundingBox();
	const paper = await firstPage.boundingBox();
	const contentWidth = await viewport.evaluate((element) => element.clientWidth);
	expect(scrollArea?.width).toBe(pane?.width);
	if (!scrollArea || !paper) {
		throw new Error('Expected the paged chapter and its viewport');
	}
	const leftGutter = paper.x - scrollArea.x;
	const rightGutter = scrollArea.x + contentWidth - (paper.x + paper.width);
	expect(leftGutter).toBeGreaterThan(12);
	expect(Math.abs(leftGutter - rightGutter)).toBeLessThanOrEqual(1);
	await page.setViewportSize({ width: 700, height: 640 });
	await expect.poll(async () => (await firstPage.boundingBox())?.width).toBe(paper.width);
	await page.setViewportSize({ width: 1280, height: 900 });
	await expect(
		workspace.getByText('Development trial · Fixed-size pages · One chapter at a time'),
	).toBeVisible();
	await expect(page.getByRole('button', { name: 'Drag Basic Menu' })).toBeVisible();
	await editor.focus();
	await editor.getByText('Format me', { exact: true }).evaluate((paragraph) => {
		window.getSelection()?.selectAllChildren(paragraph);
	});
	const bold = page.getByRole('button', { name: 'Add Bold to text.', exact: true });
	await expect(bold).toBeEnabled();
	await expect(
		page.getByRole('button', { name: 'Align text center.', exact: true }),
	).toBeDisabled();
	await bold.click();
	await expect(editor.locator('strong')).toHaveText('Format me');
	await placeCaretAtTextEnd(editor.locator('strong'));
	await pasteHtml(editor, '<p><em>!pasted</em></p>');
	await expect(firstParagraph).toHaveText('Format me!pasted');
	await expect(editor.locator('em')).toHaveText('!pasted');
	await page.keyboard.press('Meta+z');
	await expect(editor.locator('em')).toHaveCount(0);
	await page.keyboard.press('Meta+y');
	await expect(editor.locator('em')).toHaveText('!pasted');
	await expect(editor.getByText('After the break', { exact: true })).toBeAttached();
	await chooseFile(page, 'Save Project');
	await expect.poll(() => savedCaptures(calls).length).toBe(1);
	const [capture] = savedCaptures(calls);
	expect(capture.chapters).toEqual(original.chapters);
	expect(capture.edits.map(({ id }) => id)).toEqual([firstId]);
	expect(JSON.parse(body)).toEqual({
		type: 'doc',
		content: [
			{
				type: 'paragraph',
				content: [
					{ type: 'text', text: 'Format me', marks: [{ type: 'bold' }] },
					{ type: 'text', text: '!pasted', marks: [{ type: 'italic' }] },
				],
			},
			explicitBreak,
			longParagraph,
			tail,
		],
	});
	const reads = calls.filter(({ command }) => command === 'local_project_chapter');
	expect(reads.map(({ args }) => args?.id)).toEqual([firstId]);
	await chooseFile(page, 'Close Project');
	await expect(editor).toHaveCount(0);
	await chooseFile(page, 'Open Project…');
	await expect(editor.locator('strong')).toHaveText('Format me');
	await expect(editor.locator('em')).toHaveText('!pasted');
	await editor.focus();
	await editor.locator('strong').evaluate((text) => window.getSelection()?.selectAllChildren(text));
	const italic = page.getByRole('button', { name: 'Add Italic to text.', exact: true });
	await expect(italic).toBeEnabled();
	const copied = await collectClipboard(editor, 'copy');
	expect(copied.text).toBe('Format me');
	expect(copied.html).toContain('<strong>Format me</strong>');
	await expect(editor.locator('strong')).toHaveText('Format me');
	const cut = await collectClipboard(editor, 'cut');
	expect(cut).toEqual(copied);
	await expect(editor.locator('strong')).toHaveCount(0);
	await expect(editor.locator('em')).toHaveText('!pasted');
	await page.keyboard.press('Meta+z');
	await expect(editor.locator('strong')).toHaveText('Format me');
	await editor.locator('strong').evaluate((text) => window.getSelection()?.selectAllChildren(text));
	await expect(italic).toBeEnabled();
	await page.keyboard.press('Meta+i');
	await expect(editor.locator('strong em, em strong')).toHaveText('Format me');
	await placeCaretAtTextEnd(editor.locator('strong'));
	const activeBold = page.getByRole('button', { name: 'Remove Bold from text.', exact: true });
	const activeItalic = page.getByRole('button', { name: 'Remove Italic from text.', exact: true });
	await expect(activeBold).toHaveCSS('--inversion', '100%');
	await expect(activeItalic).toHaveCSS('--inversion', '100%');
	await activeBold.click();
	await expect(bold).toHaveCSS('--inversion', '0%');
	await expect(activeItalic).toHaveCSS('--inversion', '100%');
	await page.keyboard.insertText('X');
	await expect(editor.locator('strong')).toHaveText('Format me');
	await expect(editor.locator('em').last()).toHaveText('X!pasted');
	await page.keyboard.press('Meta+i');
	await expect(italic).toHaveCSS('--inversion', '0%');
	await page.keyboard.insertText('Y');
	await expect(firstParagraph).toHaveText('Format meXY!pasted');
	await expect(editor.locator('em')).toHaveText(['Format me', 'X', '!pasted']);
});

for (const caret of [
	'short paragraph end',
	'first fragment interior',
	'continuation start',
	'final fragment end',
] as const) {
	test(`development pagination trial can type after Enter at a ${caret}`, async ({
		page,
	}, testInfo) => {
		test.skip(
			!testInfo.config.metadata.manuscriptPaginationTrial,
			'Requires the development server',
		);
		const long = 'Early boats travel past the harbor wall. '.repeat(100).trim();
		const text = caret === 'short paragraph end' ? 'Opening sentence.' : long;
		const paragraph = (text: string) => ({ type: 'paragraph', content: [{ type: 'text', text }] });
		let body = JSON.stringify({ type: 'doc', content: [paragraph(text), explicitBreak, tail] });
		const calls = await mockDesktop(
			page,
			({ command, args }) => {
				switch (command) {
					case 'local_project_open':
						return original;
					case 'local_project_chapter':
						return body;
					case 'local_project_save':
						body = (args as SaveArgs).edits[0].document;
						return receipt;
					case 'local_project_close':
						return;
					default:
						throw new Error(`Unexpected command: ${command}`);
				}
			},
			{ pagedChapterTrial: true },
		);
		await page.goto('/');
		await chooseFile(page, 'Open Project…');
		const editor = page.getByRole('textbox', { name: 'Paged chapter', exact: true });
		const first = editor.locator('p').first();
		await editor.focus();
		const peer = editor.locator('p[data-peer="true"]').first();
		let offset = text.length;
		if (caret === 'short paragraph end') {
			await placeCaretAtTextEnd(first);
		} else {
			await expect(peer).toBeAttached();
			if (caret === 'first fragment interior') {
				offset = 'Early '.length;
				await selectTextRange(editor, offset, offset);
			} else if (caret === 'continuation start') {
				offset = ((await first.textContent()) ?? '').length;
				await placeCaretAtParagraphStart(editor, peer);
			} else {
				await placeCaretAtTextEnd(
					editor.locator('p[data-peer="true"]:has(+ .prosemirror-page-end)'),
				);
			}
		}
		await page.keyboard.press('Enter');
		await expect(page.getByRole('alert')).toHaveCount(0);
		await page.keyboard.press('Meta+z');
		await expect(page.getByRole('alert')).toHaveCount(0);
		await page.keyboard.press('Meta+y');
		await expect(page.getByRole('alert')).toHaveCount(0);
		await page.keyboard.insertText('New text: ');
		await expect(editor).toContainText('New text: ');
		await expect(page.getByRole('alert')).toHaveCount(0);
		await chooseFile(page, 'Save Project');
		await expect.poll(() => savedCaptures(calls).length).toBe(1);
		expect(JSON.parse(body)).toEqual({
			type: 'doc',
			content: [
				paragraph(text.slice(0, offset)),
				paragraph(`New text: ${text.slice(offset)}`),
				explicitBreak,
				tail,
			],
		});
		await chooseFile(page, 'Close Project');
		await chooseFile(page, 'Open Project…');
		await expect(editor).toContainText('New text: ');
		await expect(editor.locator('.prosemirror-page-end')).toHaveCount(1);
	});
}

test('development pagination trial keeps a short opening chapter saveable while an adjacent chapter is unread', async ({
	page,
}, testInfo) => {
	test.skip(!testInfo.config.metadata.manuscriptPaginationTrial, 'Requires the development server');
	const thirdId = '33333333333333333333333333333333';
	const outline = [...original.chapters, { id: thirdId, title: 'Third' }];
	let project = { ...original, chapters: outline };
	const opening = 'Short opening chapter.';
	const adjacent = 'Second chapter starts here.';
	let firstBody = bodyWithText(opening);
	const reads = () =>
		calls.filter(({ command }) => command === 'local_project_chapter').map(({ args }) => args?.id);
	const calls = await mockDesktop(
		page,
		({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return project;
				case 'local_project_chapter':
					if (args?.id === firstId) {
						return firstBody;
					}
					if (args?.id === secondId) {
						return bodyWithText(adjacent);
					}
					throw new Error('The third body should remain unread');
				case 'local_project_save': {
					const { edits } = args as SaveArgs;
					firstBody = edits[0].document;
					project = { ...project, commit: receipt.commit };
					return receipt;
				}
				case 'local_project_close':
					return;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ pagedChapterTrial: true },
	);

	await page.goto('/');
	await chooseFile(page, 'Open Project…');
	const editor = page.getByRole('textbox', { name: 'Paged chapter', exact: true });
	const pages = editor.locator(':scope > .prosemirror-page');
	await expect(pages).toHaveCount(1);
	await expect(pages.first().getByText(opening, { exact: true })).toBeInViewport();
	await expect(editor.getByText(adjacent, { exact: true })).toHaveCount(0);
	expect(reads()).toEqual([firstId]);

	await editor.focus();
	await editor.getByText(opening).evaluate(async (paragraph) => {
		const selection = window.getSelection();
		selection?.selectAllChildren(paragraph);
		selection?.collapseToEnd();
		await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
	});
	await page.keyboard.insertText(' Edited.');
	await expect(editor).toHaveText(`${opening} Edited.`);
	await chooseFile(page, 'Save Project');
	await expect.poll(() => savedCaptures(calls).length).toBe(1);
	const [capture] = savedCaptures(calls);
	expect(capture.chapters).toEqual(outline);
	expect(capture.edits).toEqual([{ id: firstId, document: bodyWithText(`${opening} Edited.`) }]);
	expect(reads()).toEqual([firstId]);

	await ui(page).outline.getByRole('button', { name: 'Second', exact: true }).click();
	await expect(editor.getByText(adjacent, { exact: true })).toBeInViewport();
	expect(reads()).toEqual([firstId, secondId]);
	await chooseFile(page, 'Close Project');
	await chooseFile(page, 'Open Project…');
	await expect(editor).toHaveText(`${opening} Edited.`);
	expect(reads()).toEqual([firstId, secondId, firstId]);
});

test('development pagination trial appends a third chapter and jumps to loaded chapters without resetting Undo', async ({
	page,
}, testInfo) => {
	test.skip(!testInfo.config.metadata.manuscriptPaginationTrial, 'Requires the development server');
	const thirdId = '33333333333333333333333333333333';
	const fourthId = '44444444444444444444444444444444';
	const chapters = [
		...original.chapters,
		{ id: thirdId, title: 'Third' },
		{ id: fourthId, title: 'Fourth' },
	];
	const paragraph = (text: string) => ({ type: 'paragraph', content: [{ type: 'text', text }] });
	const body = (...content: object[]) => JSON.stringify({ type: 'doc', content });
	const secondEnd = paragraph('Second ending.');
	const thirdStart = paragraph('Third opening.');
	const thirdEnd = paragraph('Third ending.');
	const bodies = new Map([
		[firstId, bodyWithText('First opening.')],
		[secondId, body(paragraph('Second opening.'), explicitBreak, secondEnd)],
		[thirdId, body(thirdStart, explicitBreak, thirdEnd)],
		[fourthId, bodyWithText('Fourth opening.')],
	]);
	const held = Promise.withResolvers<void>();
	const calls = await mockDesktop(
		page,
		async ({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return { ...original, chapters };
				case 'local_project_chapter': {
					const id = String(args?.id);
					if (id === thirdId) {
						await held.promise;
					}
					return bodies.get(id);
				}
				case 'local_project_save':
					return receipt;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ pagedNeighborTrial: true },
	);
	const reads = () =>
		calls.filter(({ command }) => command === 'local_project_chapter').map(({ args }) => args?.id);
	await page.goto('/');
	await chooseFile(page, 'Open Project…');
	const editor = page.getByRole('textbox', { name: 'Paged chapter', exact: true });
	const marker = (id: string) => editor.locator(`[data-chapter-start="${id}"]`);
	const mounted = await editor.elementHandle();
	await expect(marker(secondId)).toHaveAttribute('data-index', '1');
	expect(reads()).toEqual([firstId, secondId]);
	const first = editor.getByText('First opening.', { exact: true });
	await editor.focus();
	await placeCaretAtTextEnd(first);
	await page.keyboard.insertText(' Edited.');
	const edited = editor.getByText('First opening. Edited.', { exact: true });
	await expect(edited).toBeAttached();
	await editor.getByText('Second ending.', { exact: true }).scrollIntoViewIfNeeded();
	await expect.poll(reads).toEqual([firstId, secondId, thirdId]);
	await expect(marker(thirdId)).toHaveCount(0);
	held.resolve();
	await expect(marker(thirdId)).toHaveAttribute('data-index', '3');
	await expect(editor).toContainText('Third opening.');
	const { outline } = ui(page);
	const thirdButton = outline.getByRole('button', { name: 'Third', exact: true });
	const firstButton = outline.getByRole('button', { name: 'First', exact: true });
	await thirdButton.click();
	await expect(thirdButton).toHaveAttribute('aria-current', 'true');
	await expect(editor.getByText('Third opening.', { exact: true })).toBeInViewport();
	await expect(editor).toBeFocused();
	await firstButton.click();
	await expect(firstButton).toHaveAttribute('aria-current', 'true');
	await expect(edited).toBeInViewport();
	expect(reads()).toEqual([firstId, secondId, thirdId]);
	expect(await editor.evaluate((element, original) => element === original, mounted)).toBe(true);
	await page.keyboard.press('Meta+z');
	await expect(first).toBeAttached();
	await expect(marker(thirdId)).toBeAttached();
	await page.keyboard.press('Meta+y');
	await expect(edited).toBeAttached();
	await thirdButton.click();
	await expect(thirdButton).toHaveAttribute('aria-current', 'true');
	await page.keyboard.insertText('Edited. ');
	await expect(marker(thirdId)).toContainText('Edited. Third opening.');
	await chooseFile(page, 'Save Project');
	await expect.poll(() => savedCaptures(calls).length).toBe(1);
	const [saved] = savedCaptures(calls);
	expect(saved.chapters).toEqual(chapters);
	expect(saved.edits).toEqual([
		{ id: firstId, document: bodyWithText('First opening. Edited.') },
		{ id: thirdId, document: body(paragraph('Edited. Third opening.'), explicitBreak, thirdEnd) },
	]);
	expect(reads()).toEqual([firstId, secondId, thirdId]);
	await editor.getByText('Third ending.', { exact: true }).scrollIntoViewIfNeeded();
	await expect(marker(fourthId)).toHaveAttribute('data-index', '5');
	expect(reads()).toEqual([firstId, secondId, thirdId, fourthId]);

	await editor.focus();
	await placeCaretAtTextEnd(editor.getByText('Second ending.', { exact: true }));
	await page.keyboard.press('Delete');
	await expect(marker(thirdId)).toHaveCount(0);
	await expect(marker(fourthId)).toBeAttached();
	await chooseFile(page, 'Save Project');
	await expect.poll(() => savedCaptures(calls).length).toBe(2);
	const [, merged] = savedCaptures(calls);
	expect(merged.chapters).toEqual(chapters.filter(({ id }) => id !== thirdId));
	expect(merged.retiredChapterIds).toEqual([thirdId]);
	expect(merged.edits.map(({ id }) => id)).toEqual([secondId]);
	await editor.focus();
	await page.keyboard.press('Meta+z');
	await expect(marker(thirdId)).toContainText('Edited. Third opening.');
	await expect(marker(fourthId)).toContainText('Fourth opening.');
	await chooseFile(page, 'Save Project');
	await expect.poll(() => savedCaptures(calls).length).toBe(3);
	const [, , restored] = savedCaptures(calls);
	expect(restored.chapters).toEqual(chapters);
	expect(restored.retiredChapterIds ?? []).toEqual([]);
	expect(restored.edits.map(({ id }) => id)).toEqual([secondId, thirdId]);
});

for (const scenario of [
	'outline request',
	'retry',
	'existing scroll read',
	'superseded request',
] as const) {
	test(`development pagination trial handles a jump to the next unloaded chapter (${scenario})`, async ({
		page,
	}, testInfo) => {
		test.skip(
			!testInfo.config.metadata.manuscriptPaginationTrial,
			'Requires the development server',
		);
		const thirdId = '33333333333333333333333333333333';
		const fourthId = '44444444444444444444444444444444';
		const chapters = [
			...original.chapters,
			{ id: thirdId, title: 'Third' },
			{ id: fourthId, title: 'Fourth' },
		];
		const secondBody = JSON.stringify({
			type: 'doc',
			content: [
				{ type: 'paragraph', content: [{ type: 'text', text: 'Second opening.' }] },
				explicitBreak,
				tail,
			],
		});
		const bodies = new Map([
			[firstId, bodyWithText('First opening.')],
			[secondId, secondBody],
			[thirdId, bodyWithText('Third opening.')],
			[fourthId, bodyWithText('Fourth opening.')],
		]);
		const held = Promise.withResolvers<void>();
		let thirdAttempts = 0;
		const calls = await mockDesktop(
			page,
			async ({ command, args }) => {
				switch (command) {
					case 'local_project_open':
						return { ...original, chapters };
					case 'local_project_chapter': {
						const id = String(args?.id);
						if (id === thirdId) {
							thirdAttempts++;
							if (scenario === 'retry' && thirdAttempts === 1) {
								throw new Error('Could not read this chapter.');
							}
							await held.promise;
						}
						return bodies.get(id);
					}
					default:
						throw new Error(`Unexpected command: ${command}`);
				}
			},
			{ pagedNeighborTrial: true },
		);
		const reads = () =>
			calls
				.filter(({ command }) => command === 'local_project_chapter')
				.map(({ args }) => args?.id);
		await page.goto('/');
		await chooseFile(page, 'Open Project…');
		const editor = page.getByRole('textbox', { name: 'Paged chapter', exact: true });
		const marker = (id: string) => editor.locator(`[data-chapter-start="${id}"]`);
		await expect(marker(secondId)).toHaveAttribute('data-index', '1');
		const mounted = await editor.elementHandle();
		await editor.focus();
		await placeCaretAtTextEnd(editor.getByText('First opening.', { exact: true }));
		await page.keyboard.insertText(' Edited.');
		await expect(editor.getByText('First opening. Edited.', { exact: true })).toBeAttached();
		expect(reads()).toEqual([firstId, secondId]);

		const { outline } = ui(page);
		const first = outline.getByRole('button', { name: 'First', exact: true });
		const third = outline.getByRole('button', { name: 'Third', exact: true });
		if (scenario === 'existing scroll read') {
			await editor.getByText('After the break', { exact: true }).scrollIntoViewIfNeeded();
			await expect.poll(reads).toEqual([firstId, secondId, thirdId]);
		}
		await third.click();
		if (scenario === 'retry') {
			const retry = page.getByRole('button', { name: 'Retry next chapter' });
			await expect(retry).toBeVisible();
			await expect(first).toHaveAttribute('aria-current', 'true');
			await expect(marker(thirdId)).toHaveCount(0);
			await retry.click();
		}
		await expect(page.getByText('Loading the next chapter…')).toBeVisible();
		await expect(first).toHaveAttribute('aria-current', 'true');
		await expect(marker(thirdId)).toHaveCount(0);
		const expectedReads =
			scenario === 'retry' ? [firstId, secondId, thirdId, thirdId] : [firstId, secondId, thirdId];
		await expect.poll(reads).toEqual(expectedReads);
		await third.click();
		if (scenario === 'superseded request') {
			await first.click();
		}
		held.resolve();
		if (scenario === 'superseded request') {
			await expect(marker(thirdId)).toBeAttached();
			await expect(first).toHaveAttribute('aria-current', 'true');
			await expect(editor.getByText('First opening. Edited.')).toBeInViewport();
			expect(reads()).toEqual(expectedReads);
			return;
		}
		await expect(third).toHaveAttribute('aria-current', 'true');
		await expect(editor.getByText('Third opening.', { exact: true })).toBeInViewport();
		await expect(editor).toBeFocused();
		expect(await editor.evaluate((element, original) => element === original, mounted)).toBe(true);
		await editor.evaluate(
			() =>
				new Promise<void>((resolve) =>
					requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
				),
		);
		expect(reads()).toEqual(expectedReads);
		await page.keyboard.press('Meta+z');
		await expect(editor.getByText('First opening.', { exact: true })).toBeAttached();
		await expect(marker(thirdId)).toBeAttached();
		await third.click();
		const viewport = ui(page).workspace.locator('.viewport');
		await viewport.hover();
		await page.mouse.wheel(0, 350);
		await expect(marker(fourthId)).toBeAttached();
		expect(reads()).toEqual([...expectedReads, fourthId]);
	});
}

for (const scenario of [
	'outline request',
	'retry',
	'superseded request',
	'upward scroll',
	'upward scroll retry',
] as const) {
	test(`development pagination trial loads the previous unloaded chapter (${scenario})`, async ({
		page,
	}, testInfo) => {
		test.skip(
			!testInfo.config.metadata.manuscriptPaginationTrial,
			'Requires the development server',
		);
		const thirdId = '33333333333333333333333333333333';
		const fourthId = '44444444444444444444444444444444';
		const fifthId = '55555555555555555555555555555555';
		const chapters = [
			...original.chapters,
			{ id: thirdId, title: 'Third' },
			{ id: fourthId, title: 'Fourth' },
			{ id: fifthId, title: 'Fifth' },
		];
		const paragraph = (text: string) => ({ type: 'paragraph', content: [{ type: 'text', text }] });
		const body = (...content: object[]) => JSON.stringify({ type: 'doc', content });
		const fourthTail = paragraph(
			'The rest of Chapter Four stays below the viewport. '.repeat(105).trim(),
		);
		const scroll = scenario === 'upward scroll' || scenario === 'upward scroll retry';
		const retry = scenario === 'retry' || scenario === 'upward scroll retry';
		const previous = scroll
			? 'The previous chapter takes up several pages. '.repeat(150).trim()
			: 'Third opening.';
		const bodies = new Map([
			[firstId, bodyWithText('The opening was too long to see at once. '.repeat(115))],
			[thirdId, bodyWithText(previous)],
			[fourthId, body(paragraph('Fourth opening.'), explicitBreak, fourthTail)],
		]);
		const held = Promise.withResolvers<void>();
		let attempts = 0;
		const calls = await mockDesktop(
			page,
			async ({ command, args }) => {
				switch (command) {
					case 'local_project_open':
						return { ...original, chapters };
					case 'local_project_chapter': {
						const id = String(args?.id);
						if (id === thirdId) {
							attempts++;
							if (retry && attempts === 1) {
								throw new Error('Chapter could not be read');
							}
							await held.promise;
						}
						return bodies.get(id);
					}
					case 'local_project_save':
						return receipt;
					default:
						throw new Error(`Unexpected command: ${command}`);
				}
			},
			{ pagedNeighborTrial: true },
		);
		const reads = () =>
			calls
				.filter(({ command }) => command === 'local_project_chapter')
				.map(({ args }) => args?.id);
		await page.goto('/');
		await chooseFile(page, 'Open Project…');
		const editor = page.getByRole('textbox', { name: 'Paged chapter', exact: true });
		await expect(editor.getByText(/The opening was too long/).first()).toBeAttached();
		const { outline } = ui(page);
		const button = (name: string) => outline.getByRole('button', { name, exact: true });
		await button('Fourth').click();
		const marker = (id: string) => editor.locator(`[data-chapter-start="${id}"]`);
		await expect(marker(fourthId)).toHaveAttribute('data-index', '0');
		const mounted = await editor.elementHandle();
		expect(reads()).toEqual([firstId, fourthId]);
		await editor.focus();
		await placeCaretAtParagraphStart(editor, editor.getByText('Fourth opening.', { exact: true }));
		await page.keyboard.insertText('Edited. ');
		await expect(marker(fourthId)).toHaveText('Edited. Fourth opening.');
		if (scroll) {
			await ui(page).workspace.locator('.viewport').hover();
			await page.mouse.wheel(0, -350);
		} else {
			await button('Third').click();
		}
		if (retry) {
			const retryButton = page.getByRole('button', { name: 'Retry previous chapter' });
			await expect(retryButton).toBeVisible();
			await expect(button('Fourth')).toHaveAttribute('aria-current', 'true');
			await retryButton.click();
		}
		await expect(page.getByText('Loading the previous chapter…')).toBeVisible();
		await expect(button('Fourth')).toHaveAttribute('aria-current', 'true');
		await expect(marker(thirdId)).toHaveCount(0);
		const retained = marker(fourthId).getByText('Edited. Fourth opening.', { exact: true });
		let oldTop: number | undefined;
		if (scenario === 'superseded request') {
			await button('Fourth').click();
		}
		if (scenario === 'superseded request' || scroll) {
			oldTop = (await retained.boundingBox())?.y;
		}
		held.resolve();
		await expect(marker(thirdId)).toHaveAttribute('data-index', '0');
		if (scroll) {
			await expect
				.poll(async () => Number(await marker(fourthId).getAttribute('data-index')))
				.toBeGreaterThan(2);
			await expect(button('Fourth')).toHaveAttribute('aria-current', 'true');
			await expect
				.poll(async () => Math.abs(((await retained.boundingBox())?.y ?? Infinity) - (oldTop ?? 0)))
				.toBeLessThan(2);
			await editor.focus();
			await expect
				.poll(() =>
					retained.evaluate((paragraph) => {
						const selection = window.getSelection();
						return selection?.isCollapsed && paragraph.contains(selection.anchorNode)
							? selection.anchorOffset
							: -1;
					}),
				)
				.toBe('Edited. '.length);
			await page.keyboard.press('Meta+z');
			await expect(marker(fourthId)).toHaveText('Fourth opening.');
			await expect(marker(thirdId)).toBeAttached();
			expect(reads()).toEqual(
				retry ? [firstId, fourthId, thirdId, thirdId] : [firstId, fourthId, thirdId],
			);
			return;
		}
		await expect(marker(fourthId)).toHaveAttribute('data-index', '1');
		if (scenario === 'superseded request') {
			await expect(button('Fourth')).toHaveAttribute('aria-current', 'true');
			await expect(retained).toBeInViewport();
			await expect
				.poll(async () => Math.abs(((await retained.boundingBox())?.y ?? Infinity) - (oldTop ?? 0)))
				.toBeLessThan(2);
			expect(reads()).toEqual([firstId, fourthId, thirdId]);
			return;
		}
		await expect(button('Third')).toHaveAttribute('aria-current', 'true');
		await expect(marker(thirdId).getByText('Third opening.')).toBeInViewport();
		expect(await editor.evaluate((element, original) => element === original, mounted)).toBe(true);
		await page.keyboard.press('Meta+z');
		await expect(marker(fourthId)).toHaveText('Fourth opening.');
		await expect(marker(thirdId)).toBeAttached();
		await page.keyboard.press('Meta+y');
		await expect(marker(fourthId)).toHaveText('Edited. Fourth opening.');
		await button('Third').click();
		await page.keyboard.insertText('Earlier. ');
		await expect(marker(thirdId)).toHaveText('Earlier. Third opening.');
		await chooseFile(page, 'Save Project');
		await expect.poll(() => savedCaptures(calls).length).toBe(1);
		const [edited] = savedCaptures(calls);
		expect(edited.chapters).toEqual(chapters);
		expect(new Map(edited.edits.map(({ id, document }) => [id, document]))).toEqual(
			new Map([
				[thirdId, bodyWithText('Earlier. Third opening.')],
				[fourthId, body(paragraph('Edited. Fourth opening.'), explicitBreak, fourthTail)],
			]),
		);
		expect(reads()).toEqual(
			scenario === 'retry' ? [firstId, fourthId, thirdId, thirdId] : [firstId, fourthId, thirdId],
		);

		await editor.focus();
		await placeCaretAtTextEnd(editor.getByText('Earlier. Third opening.', { exact: true }));
		await page.keyboard.press('Delete');
		await expect(marker(fourthId)).toHaveCount(0);
		await expect(button('Fourth')).toHaveCount(0);
		expect(await editor.evaluate((element, original) => element === original, mounted)).toBe(true);
		await chooseFile(page, 'Save Project');
		await expect.poll(() => savedCaptures(calls).length).toBe(2);
		const [, merged] = savedCaptures(calls);
		expect(merged.retiredChapterIds).toEqual([fourthId]);
		await editor.focus();
		await page.keyboard.press('Meta+z');
		await expect(marker(fourthId)).toHaveText('Edited. Fourth opening.');
		await expect(button('Fourth')).toBeAttached();
	});
}

test('development pagination trial admits a held neighbor on a new page without changing Undo or Save', async ({
	page,
}, testInfo) => {
	test.skip(!testInfo.config.metadata.manuscriptPaginationTrial, 'Requires the development server');
	const third = { id: '33333333333333333333333333333333', title: 'Third' };
	const chapters = [...original.chapters, third];
	let project = { ...original, chapters };
	const opening = 'Short opening chapter.';
	const adjacent = 'Second chapter starts here.';
	const secondParagraph = { type: 'paragraph', content: [{ type: 'text', text: adjacent }] };
	const bodies = new Map([
		[firstId, bodyWithText(opening)],
		[secondId, JSON.stringify({ type: 'doc', content: [secondParagraph, explicitBreak, tail] })],
		[third.id, bodyWithText('Third opening.')],
	]);
	const held = Promise.withResolvers<void>();
	const calls = await mockDesktop(
		page,
		async ({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return project;
				case 'local_project_chapter': {
					const id = String(args?.id);
					if (id === secondId) {
						await held.promise;
					}
					const body = bodies.get(id);
					if (body === undefined) {
						throw new Error(`Unexpected chapter read: ${id}`);
					}
					return body;
				}
				case 'local_project_save': {
					const { edits } = args as SaveArgs;
					for (const { id, document } of edits) {
						bodies.set(id, document);
					}
					project = { ...project, commit: receipt.commit };
					return receipt;
				}
				case 'local_project_close':
					return;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ pagedNeighborTrial: true },
	);
	const reads = () =>
		calls.filter(({ command }) => command === 'local_project_chapter').map(({ args }) => args?.id);
	await page.setViewportSize({ width: 1200, height: 1480 });
	await page.goto('/');
	await chooseFile(page, 'Open Project…');
	const editor = page.getByRole('textbox', { name: 'Paged chapter', exact: true });
	const first = editor.locator('.prosemirror-page').first();
	const next = editor.locator(`[data-chapter-start="${secondId}"]`);
	await expect(page.getByText('Loading the next chapter…')).toBeVisible();
	expect(reads()).toEqual([firstId, secondId]);
	await expect(first).toHaveText(opening);
	await expect(next).toHaveCount(0);
	await editor.focus();
	await page.keyboard.insertText('Edited ');
	await expect(first).toHaveText(`Edited ${opening}`);
	const caret = () =>
		first.locator('p').evaluate((paragraph) => {
			const selection = window.getSelection();
			return selection?.isCollapsed && paragraph.contains(selection.anchorNode)
				? selection.anchorOffset
				: -1;
		});
	await expect.poll(caret).toBe(7);
	const openingTop = (await first.locator('p').boundingBox())?.y;
	held.resolve();
	await expect(next.getByText(adjacent)).toBeInViewport();
	await expect(first).not.toContainText(adjacent);
	await expect(next).toHaveAttribute('data-index', '1');
	await expect.poll(caret).toBe(7);
	await expect.poll(async () => (await first.locator('p').boundingBox())?.y).toBe(openingTop);
	await page.keyboard.press('Meta+z');
	await expect(first).toHaveText(opening);
	await expect(next).toContainText(adjacent);
	await page.keyboard.press('Meta+y');
	await expect(first).toHaveText(`Edited ${opening}`);
	await chooseFile(page, 'Save Project');
	await expect.poll(() => savedCaptures(calls).length).toBe(1);
	const [openingSave] = savedCaptures(calls);
	expect(openingSave.chapters).toEqual(chapters);
	expect(openingSave.edits).toEqual([{ id: firstId, document: bodyWithText(`Edited ${opening}`) }]);
	await page.setViewportSize({ width: 1200, height: 640 });
	await expect(next.getByText(adjacent)).not.toBeInViewport();
	await next.getByText(adjacent).scrollIntoViewIfNeeded();
	await expect(next.getByText(adjacent)).toBeInViewport();
	await next.getByText(adjacent).evaluate(async (paragraph) => {
		const editor = paragraph.closest<HTMLElement>('[contenteditable]');
		const text = paragraph.firstChild;
		if (!editor || !(text instanceof Text)) {
			throw new Error('Expected editable adjacent text');
		}
		editor.focus();
		await new Promise<void>((resolve) => {
			document.addEventListener('selectionchange', () => queueMicrotask(resolve), { once: true });
			window.getSelection()?.collapse(text, 0);
		});
	});
	await page.keyboard.insertText('Also edited. ');
	await expect(next).toContainText(`Also edited. ${adjacent}`);
	await chooseFile(page, 'Save Project');
	await expect.poll(() => savedCaptures(calls).length).toBe(2);
	const [, adjacentSave] = savedCaptures(calls);
	expect(adjacentSave.chapters).toEqual(chapters);
	expect(adjacentSave.edits.map(({ id }) => id)).toEqual([secondId]);
	expect(JSON.parse(adjacentSave.edits[0].document)).toEqual({
		type: 'doc',
		content: [
			{ type: 'paragraph', content: [{ type: 'text', text: `Also edited. ${adjacent}` }] },
			explicitBreak,
			tail,
		],
	});
	await chooseFile(page, 'Close Project');
	await chooseFile(page, 'Open Project…');
	await expect(first).toHaveText(`Edited ${opening}`);
	await expect(next).toContainText(`Also edited. ${adjacent}`);
	expect(reads().filter((id) => id !== third.id)).toEqual([firstId, secondId, firstId, secondId]);

	await page.setViewportSize({ width: 1200, height: 1480 });
	await editor.focus();
	const firstText = `Edited ${opening}`;
	await selectTextRange(editor, firstText.length + 'Also'.length, 'Edited Short '.length);
	const copiedAcrossChapters = await collectClipboard(editor, 'copy');
	expect(copiedAcrossChapters.text).toBe('opening chapter.\n\nAlso');
	expect(copiedAcrossChapters.html).toContain('opening chapter.');
	expect(copiedAcrossChapters.html).toContain('Also');
	expect(copiedAcrossChapters.html).not.toMatch(/data-chapter-start|prosemirror-page/);
	await page.keyboard.press('Backspace');
	await expect(page.getByRole('alert')).toContainText('This edit could not be verified');
	await expect(first).toHaveText(firstText);
	await expect(next).toContainText(`Also edited. ${adjacent}`);
	await placeCaretAtParagraphStart(editor, first.locator('p').first());
	const overflow = 'The harbor filled with boats at sunrise. '.repeat(100);
	await pasteHtml(editor, `<p>${overflow}</p>`);
	await expect.poll(async () => Number(await next.getAttribute('data-index'))).toBeGreaterThan(1);
	await expect(next.getByText(`Also edited. ${adjacent}`, { exact: true })).toBeAttached();
	await expect(page.getByRole('alert')).toHaveCount(0);
	const firstChapterText = () =>
		editor.evaluate((element) => {
			const pages = Array.from(element.children);
			const boundary = pages.findIndex(
				(page, index) => index > 0 && page.hasAttribute('data-chapter-start'),
			);
			return pages
				.slice(0, boundary)
				.map((page) => page.textContent)
				.join('');
		});
	const pastedText = await firstChapterText();
	expect(pastedText.startsWith(overflow.trimEnd())).toBe(true);
	expect(pastedText.endsWith(`Edited ${opening}`)).toBe(true);
	await page.keyboard.press('Meta+z');
	await expect(first).toHaveText(`Edited ${opening}`);
	await expect(next).toHaveAttribute('data-index', '1');
	await expect(page.getByRole('alert')).toHaveCount(0);
	await page.keyboard.press('Meta+y');
	await expect.poll(async () => Number(await next.getAttribute('data-index'))).toBeGreaterThan(1);
	await expect.poll(firstChapterText).toBe(pastedText);
	await expect(next.getByText(`Also edited. ${adjacent}`, { exact: true })).toBeAttached();
	await expect(page.getByRole('alert')).toHaveCount(0);
	await chooseFile(page, 'Save Project');
	await expect.poll(() => savedCaptures(calls).length).toBe(3);
	const [, , redoneSave] = savedCaptures(calls);
	expect(redoneSave.edits).toEqual([{ id: firstId, document: bodyWithText(pastedText) }]);
});

for (const action of [
	'deliberately merges',
	'cuts across',
	'types across',
	'pastes across',
	'pastes rich text across',
	'pastes plain paragraphs across',
	'pastes overflowing paragraphs across',
	'pastes rich paragraphs across',
	'cuts from a continued paragraph across',
	'types from a continued paragraph across',
	'pastes from a continued paragraph across',
	'cuts from an earlier fragment across',
	'pastes into a split ending paragraph across',
	'cuts to the final fragment of a split paragraph across',
	'cuts between two split paragraphs across',
	'pastes between two split paragraphs across',
] as const) {
	test(`development pagination trial ${action} a chapter boundary and restores it with Undo`, async ({
		page,
	}, testInfo) => {
		test.skip(
			!testInfo.config.metadata.manuscriptPaginationTrial,
			'Requires the development server',
		);
		let project = original;
		const continued = action.includes('continued paragraph');
		const bothSplit = action.includes('two split paragraphs');
		const earlierStart = action.includes('earlier fragment') || bothSplit;
		const lastEnd = action.includes('final fragment of a split paragraph');
		const splitEnd = action.includes('split ending paragraph') || bothSplit || lastEnd;
		const longStart = continued || earlierStart;
		const prefix = longStart ? 'The harbor filled with boats at sunrise. '.repeat(70) : '';
		const opening = `${prefix}First stays.`;
		const startOffset = earlierStart ? 'The harbor '.length : prefix.length + 'First '.length;
		const openingKept = opening.slice(0, startOffset);
		const closing = splitEnd
			? `Second joins. ${'The tide was still rising. '.repeat(110).trim()}`
			: 'Second joins.';
		const endOffset = lastEnd ? closing.length - 'rising.'.length : 'Second '.length;
		const selectionText = `${opening.slice(startOffset)}\n\n${closing.slice(0, endOffset)}`;
		const first = { type: 'paragraph', content: [{ type: 'text', text: opening }] };
		const second = {
			type: 'paragraph',
			content: [{ type: 'text', text: closing, marks: [{ type: 'italic' }] }],
		};
		const body = (content: object[]) => JSON.stringify({ type: 'doc', content });

		const bodies = new Map([
			[firstId, body([first])],
			[secondId, body([second, explicitBreak, tail])],
		]);
		const calls = await mockDesktop(
			page,
			({ command, args }) => {
				switch (command) {
					case 'local_project_open':
						return project;
					case 'local_project_chapter':
						return bodies.get(String(args?.id));
					case 'local_project_save': {
						const capture = args as SaveArgs;
						for (const { id, document } of capture.edits) {
							bodies.set(id, document);
						}
						for (const id of capture.retiredChapterIds ?? []) {
							bodies.delete(id);
						}
						project = { ...project, commit: receipt.commit, chapters: capture.chapters };
						return receipt;
					}
					case 'local_project_close':
						return;
					default:
						throw new Error(`Unexpected command: ${command}`);
				}
			},
			{ pagedNeighborTrial: true },
		);
		await page.goto('/');
		await chooseFile(page, 'Open Project…');
		const editor = page.getByRole('textbox', { name: 'Paged chapter', exact: true });
		const { outline } = ui(page);
		const next = editor.locator(`[data-chapter-start="${secondId}"]`);
		const nextText = editor.getByText('Second joins.', { exact: true });
		if (longStart) {
			const lastFragment = editor
				.locator('p[data-peer="true"]')
				.filter({ hasText: 'First stays.' });
			await lastFragment.scrollIntoViewIfNeeded();
		}
		await expect(next).toBeAttached();
		const chapterPageIndex = (await next.getAttribute('data-index')) ?? '';
		if (longStart) {
			expect(Number(chapterPageIndex)).toBeGreaterThan(1);
		}
		if (splitEnd) {
			await expect(
				editor
					.locator(`[data-chapter-start="${secondId}"] ~ .prosemirror-page p[data-peer="true"]`)
					.first(),
			).toBeAttached();
		}
		await editor.focus();
		const rangeEdit = action !== 'deliberately merges';
		const richPaste = action === 'pastes rich text across';
		const richParagraphs =
			action === 'pastes rich paragraphs across' ||
			action === 'pastes from a continued paragraph across' ||
			action === 'pastes into a split ending paragraph across' ||
			action === 'pastes between two split paragraphs across';
		const overflowing = action === 'pastes overflowing paragraphs across';
		const plainParagraphs = action === 'pastes plain paragraphs across' || overflowing;
		const intervening = overflowing ? Array.from({ length: 60 }, (_, i) => `Line ${i + 1}`) : [''];
		const paragraphs = ['one', ...intervening, 'last:'];
		const typing =
			action === 'types across' || action === 'types from a continued paragraph across';
		const insertion = typing ? 'x' : action === 'pastes across' ? 'still ' : '';
		if (rangeEdit) {
			await selectTextRange(editor, opening.length + endOffset, startOffset);
		}
		if (action.startsWith('cuts')) {
			const clipboard = await collectClipboard(editor, 'cut');
			expect(clipboard.text).toBe(selectionText);
			expect(clipboard.html).toContain('<em>Second ');
			expect(clipboard.html).not.toMatch(/data-chapter-start|prosemirror-page/);
		} else if (typing) {
			await page.keyboard.press(insertion);
		} else if (action === 'pastes across' || plainParagraphs) {
			await pasteHtml(editor, '<p>One paragraph</p><h2>A heading</h2>');
			await expect(page.getByRole('alert')).toContainText('This replacement could not be verified');
			await expect(outline.getByRole('listitem')).toHaveText(['First', 'Second']);
			await editor.evaluate(
				(target, text) => {
					const clipboardData = new DataTransfer();
					clipboardData.setData('text/plain', text);
					target.dispatchEvent(
						new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }),
					);
				},
				plainParagraphs ? paragraphs.join('\r\n') : insertion,
			);
		} else if (richParagraphs) {
			await pasteHtml(
				editor,
				'<div><b>bold<br>next</b><i>italic</i></div><div><br></div><div>last:</div>',
				'bold\nnextitalic\n\nlast:',
			);
		} else if (richPaste) {
			await pasteHtml(
				editor,
				'<div><b>bold</b><span style="font-style: italic">italic</span>:</div>',
				'bolditalic:\n',
			);
		} else {
			await placeCaretAtTextEnd(editor.getByText('First stays.', { exact: true }));
			await page.keyboard.press('Delete');
		}
		await expect(next).toHaveCount(0);
		await expect(outline.getByRole('listitem')).toHaveText(['First']);
		if (overflowing) {
			await expect.poll(async () => editor.locator('.prosemirror-page').count()).toBeGreaterThan(2);
		}
		const remaining = rangeEdit ? closing.slice(endOffset) : closing;
		const italicText = richPaste || richParagraphs ? `italic${remaining}` : remaining;
		const readItalics = async () => (await editor.locator('em').allTextContents()).join('');
		await expect.poll(readItalics).toBe(italicText);
		await page.keyboard.press('Meta+z');
		await expect(next).toHaveAttribute('data-index', chapterPageIndex);
		await expect(outline.getByRole('listitem')).toHaveText(['First', 'Second']);
		await expect(next.locator('em').first()).toContainText('Second joins.');
		if (rangeEdit) {
			const restoredSelection = await collectClipboard(editor, 'copy');
			expect(restoredSelection.text).toBe(selectionText);
			await page.keyboard.press('Meta+y');
		} else {
			await placeCaretAtParagraphStart(editor, nextText);
			await page.keyboard.press('Backspace');
		}
		await expect(next).toHaveCount(0);
		await expect(outline.getByRole('listitem')).toHaveText(['First']);
		await expect(page.getByRole('alert')).toHaveCount(0);
		await chooseFile(page, 'Save Project');
		await expect.poll(() => savedCaptures(calls).length).toBe(1);
		const [merged] = savedCaptures(calls);
		expect(merged.chapters).toEqual([original.chapters[0]]);
		expect(merged.retiredChapterIds).toEqual([secondId]);
		expect(merged.edits.map((edit) => edit.id)).toEqual([firstId]);
		const plain = (text: string) => ({ type: 'text', text });
		const marked = (text: string, type: string) => ({ ...plain(text), marks: [{ type }] });
		const paragraph = (...content: ReturnType<typeof plain>[]) => ({
			type: 'paragraph',
			...(content.length ? { content } : {}),
		});
		const rich = [marked('bold', 'bold'), marked('italic', 'italic'), plain(':')];
		const retained = marked(remaining, 'italic');
		let expected: object[] = [first, second];
		if (richParagraphs) {
			expected = [
				paragraph(plain(openingKept), marked('bold', 'bold')),
				paragraph(marked('next', 'bold'), marked('italic', 'italic')),
				paragraph(),
				paragraph(plain('last:'), retained),
			];
		} else if (plainParagraphs) {
			const middle = intervening.map((line) => (line ? paragraph(plain(line)) : paragraph()));
			expected = [paragraph(plain('First one')), ...middle, paragraph(plain('last:'), retained)];
		} else if (rangeEdit) {
			expected = [
				paragraph(plain(`${openingKept}${insertion}`), ...(richPaste ? rich : []), retained),
			];
		}
		expect(JSON.parse(merged.edits[0].document)).toEqual({
			type: 'doc',
			content: [...expected, explicitBreak, tail],
		});
		await editor.focus();
		await page.keyboard.press('Meta+z');
		await expect(next).toHaveAttribute('data-index', chapterPageIndex);
		await expect(outline.getByRole('listitem')).toHaveText(['First', 'Second']);
		await chooseFile(page, 'Save Project');
		await expect.poll(() => savedCaptures(calls).length).toBe(2);
		const [, restored] = savedCaptures(calls);
		expect(restored.chapters).toEqual(original.chapters);
		expect(restored.retiredChapterIds ?? []).toEqual([]);
		expect(restored.edits.map(({ id, document }) => ({ id, body: JSON.parse(document) }))).toEqual([
			{ id: firstId, body: { type: 'doc', content: [first] } },
			{ id: secondId, body: { type: 'doc', content: [second, explicitBreak, tail] } },
		]);
		await editor.focus();
		await page.keyboard.press('Meta+y');
		await expect(next).toHaveCount(0);
		await chooseFile(page, 'Save Project');
		await expect.poll(() => savedCaptures(calls).length).toBe(3);
		const [, , redone] = savedCaptures(calls);
		expect(redone.edits).toEqual(merged.edits);
		expect(redone.retiredChapterIds).toEqual([secondId]);
		await chooseFile(page, 'Close Project');
		await chooseFile(page, 'Open Project…');
		await expect.poll(readItalics).toBe(italicText);
		if (richPaste || richParagraphs) {
			await expect(editor.locator('strong')).toHaveText(
				richParagraphs ? ['bold', 'next'] : ['bold'],
			);
		}
		await expect(editor.locator('.prosemirror-page-end')).toHaveCount(1);
		await expect(outline.getByRole('listitem')).toHaveText(['First']);
	});
}

test('development pagination trial ignores a late neighboring chapter after Close', async ({
	page,
}, testInfo) => {
	test.skip(!testInfo.config.metadata.manuscriptPaginationTrial, 'Requires the development server');
	const held = Promise.withResolvers<void>();
	const returned = Promise.withResolvers<void>();
	await mockDesktop(
		page,
		async ({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return original;
				case 'local_project_chapter':
					if (args?.id === secondId) {
						await held.promise;
						returned.resolve();
						return bodyWithText('Late neighbor');
					}
					return bodyWithText('Short opening chapter.');
				case 'local_project_close':
					return;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ pagedNeighborTrial: true },
	);
	await page.goto('/');
	await chooseFile(page, 'Open Project…');
	await expect(page.getByText('Loading the next chapter…')).toBeVisible();
	await chooseFile(page, 'Close Project');
	await expect(page.getByRole('heading', { name: 'No project open' })).toBeVisible();
	held.resolve();
	await returned.promise;
	await page.evaluate(
		() =>
			new Promise<void>((resolve) =>
				requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
			),
	);
	await expect(page.getByRole('textbox', { name: 'Paged chapter', exact: true })).toHaveCount(0);
	await expect(page.getByText('Late neighbor')).toHaveCount(0);
});

async function openManuscriptTrial(page: Page): Promise<Locator> {
	await page.goto('/');
	const { workspace, editor: defaultEditor, chapterEditor, button } = ui(page);
	await chooseFile(page, 'Open Project…');
	await expect(chapterEditor).toBeEditable();
	await expect(defaultEditor).toHaveCount(0);
	await expect(button('Open Incremental Manuscript Trial')).toHaveCount(0);
	await button('Open Manuscript Merge Trial').click();
	const editor = workspace.getByRole('textbox', { name: 'Manuscript text', exact: true });
	await expect(editor).toBeEditable();
	return editor;
}

async function deleteManuscriptBoundary(page: Page, editor: Locator): Promise<void> {
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(1);
	await editor.locator('em').evaluate((element) => {
		const text = element.firstChild;
		if (!text) {
			throw new Error('Expected the start of Chapter Two');
		}
		element.closest<HTMLElement>('[contenteditable]')?.focus();
		window.getSelection()?.collapse(text, 0);
	});
	await page.keyboard.press('Backspace');
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
}

function savedCaptures(calls: Call[]): SaveArgs[] {
	return calls
		.filter(({ command }) => command === 'local_project_save')
		.map(({ args }) => args as SaveArgs);
}

test('the opt-in manuscript merges, undoes, redoes and reopens the authored save', async ({
	page,
}) => {
	let project = original;
	const bodies = new Map([
		[firstId, firstBody],
		[secondId, secondBody],
	]);
	const calls = await mockDesktop(
		page,
		({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return project;
				case 'local_project_chapter':
					return bodies.get(String(args?.id));
				case 'local_project_save': {
					const { chapters, edits, retiredChapterIds } = args as SaveArgs;
					for (const id of retiredChapterIds ?? []) {
						bodies.delete(id);
					}
					for (const { id, document } of edits) {
						bodies.set(id, document);
					}
					project = { ...project, chapters, commit: receipt.commit };
					return receipt;
				}
				case 'local_project_close':
				case 'local_project_finish_exit':
					return;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ manuscriptMergeTrial: true },
	);
	const editor = await openManuscriptTrial(page);
	const { workspace } = ui(page);
	const order = workspace.getByRole('list', { name: 'Manuscript chapter order' });
	await expect(order.getByRole('listitem')).toHaveText(['First', 'Second']);
	await deleteManuscriptBoundary(page, editor);
	await expect(order.getByRole('listitem')).toHaveText(['First']);
	await page.keyboard.press('ControlOrMeta+z');
	await expect(order.getByRole('listitem')).toHaveText(['First', 'Second']);
	await expectFileEnabled(page, 'Save Project', false);
	await editor.focus();
	await page.keyboard.press('ControlOrMeta+Shift+z');
	await expect(order.getByRole('listitem')).toHaveText(['First']);
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [capture] = savedCaptures(calls);
	expect(capture).toMatchObject({
		baseCommit: original.commit,
		chapters: original.chapters.slice(0, 1),
		retiredChapterIds: [secondId],
	});
	expect(capture.edits.map(({ id }) => id)).toEqual([firstId]);
	expect(JSON.parse(capture.edits[0].document)).toEqual(mergedBody);

	await emitExit(page);
	await expect.poll(() => calls.at(-1)?.command).toBe('local_project_finish_exit');
	const reopened = await openManuscriptTrial(page);
	await expect(order.getByRole('listitem')).toHaveText(['First']);
	await expect(reopened.locator('strong')).toHaveText('First chapter');
	await expect(reopened.locator('em')).toHaveText('Second chapter');
	await expect(reopened.locator('[data-authored-page-break]')).toHaveCount(1);
	await expect(reopened.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
});

test('the main-area trial saves a cross-page merge without serializing its page gap', async ({
	page,
}) => {
	await page.setViewportSize({ width: 1100, height: 1100 });
	const opening =
		'The harbor was quiet at first light. A ferry passed the bridge in the early mist. '.repeat(6);
	const calls = await mockDesktop(
		page,
		({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return original;
				case 'local_project_chapter':
					return args?.id === firstId ? bodyWithText(opening) : secondBody;
				case 'local_project_save':
					return receipt;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ manuscriptMergeTrial: true },
	);
	const editor = await openManuscriptTrial(page);
	await expect(
		page.getByRole('main').getByRole('textbox', { name: 'Manuscript text' }),
	).toBeVisible();
	const gap = editor.locator('[data-stacked-page-gap]');
	await expect(gap).toBeVisible();
	async function gapOffset(): Promise<number> {
		return gap.evaluate((element) => {
			const paragraph = element.closest('p');
			if (!paragraph) {
				throw new Error('Expected a gap within the opening paragraph');
			}
			const range = document.createRange();
			range.setStart(paragraph, 0);
			range.setEndBefore(element);
			return range.toString().length;
		});
	}
	const split = await gapOffset();
	const start = split - 5;
	const selection = await editor.evaluate((element, start) => {
		const left = element.querySelector('p')?.firstChild;
		const right = element.querySelector('em')?.firstChild;
		if (!(left instanceof Text) || !right) {
			throw new Error('Expected text on both sides of the chapter marker');
		}
		element.focus();
		const selection = window.getSelection();
		selection?.setBaseAndExtent(left, start, right, 'Second '.length);
		return selection?.toString();
	}, start);
	expect(selection).toContain('Second');
	const { workspace, button } = ui(page);
	await button('Use wide pages').click();
	await expect.poll(gapOffset).toBeGreaterThan(split);
	await expect.poll(() => page.evaluate(() => window.getSelection()?.toString())).toBe(selection);
	await page.keyboard.insertText('[joined]');
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
	await page.keyboard.press('ControlOrMeta+z');
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(1);
	await page.keyboard.press('ControlOrMeta+Shift+z');
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(0);
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [capture] = savedCaptures(calls);
	expect(capture.retiredChapterIds).toEqual([secondId]);
	expect(capture.chapters).toEqual(original.chapters.slice(0, 1));
	expect(capture.edits.map(({ id }) => id)).toEqual([firstId]);
	const joined = {
		type: 'paragraph',
		content: [
			{ type: 'text', text: opening.slice(0, start) + '[joined]' },
			{ type: 'text', marks: [{ type: 'italic' }], text: 'chapter' },
		],
	};
	expect(JSON.parse(capture.edits[0].document)).toEqual({
		type: 'doc',
		content: [joined, explicitBreak, tail],
	});
});

test('undoing an in-flight merge keeps the restored chapter pending after Check Save', async ({
	page,
}) => {
	const pending = Promise.withResolvers<void>();
	let saves = 0;
	const calls = await mockDesktop(
		page,
		async ({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return original;
				case 'local_project_chapter':
					return args?.id === firstId ? firstBody : secondBody;
				case 'local_project_save':
					saves++;
					if (saves === 1) {
						await pending.promise;
						throw new Error('Merge reply lost');
					}
					return { ...receipt, commit: 'restored-commit' };
				case 'local_project_check_save':
					return receipt;
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		},
		{ manuscriptMergeTrial: true },
	);
	const editor = await openManuscriptTrial(page);
	const { workspace, button } = ui(page);
	await deleteManuscriptBoundary(page, editor);
	await chooseFile(page, 'Save Project');
	await expect.poll(() => saves).toBe(1);
	await editor.focus();
	await page.keyboard.press('ControlOrMeta+z');
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(1);
	pending.resolve();
	await expect(workspace.getByRole('alert')).toContainText('Merge reply lost');
	await button('Check Save').click();
	await expect(workspace.getByText('There are unsaved edits.')).toBeVisible();
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [merged, restored] = savedCaptures(calls);
	expect(merged.retiredChapterIds).toEqual([secondId]);
	expect(restored.baseCommit).toBe(receipt.commit);
	expect(restored.chapters).toEqual(original.chapters);
	expect(restored.retiredChapterIds).toBeUndefined();
	expect(restored.edits).toEqual([
		{ id: firstId, document: firstBody },
		{ id: secondId, document: secondBody },
	]);
});

const incrementalProject = {
	...original,
	chapters: Array.from({ length: 6 }, (_, index) => ({
		id: String(index + 1).repeat(32),
		title: `Chapter ${index + 1}`,
	})),
};

function incrementalBody(id: unknown): string {
	const index = incrementalProject.chapters.findIndex((chapter) => chapter.id === id);
	if (index < 0) {
		throw new Error('Unexpected chapter ID');
	}
	return bodyWithText(`Text ${index + 1}.`);
}

function chapterReads(calls: Call[]) {
	return calls
		.filter(({ command }) => command === 'local_project_chapter')
		.map(({ args }) => args?.id);
}

async function openIncrementalProject(page: Page) {
	await page.goto('/');
	await chooseFile(page, 'Open Project…');
	await expectManuscript(page);
	const { editor, outline } = ui(page);
	return {
		editor,
		chapter: (number: number) =>
			outline.getByRole('button', { name: `Chapter ${number}`, exact: true }),
	};
}

for (const outcome of ['failed', 'canceled'] as const) {
	test(`a ${outcome} initial read can be retried without reopening or Project Outline`, async ({
		page,
	}) => {
		const firstRead = Promise.withResolvers<string>();
		let reads = 0;
		const calls = await mockDesktop(page, ({ command, args }) => {
			switch (command) {
				case 'local_project_open':
					return original;
				case 'local_project_chapter':
					if (args?.id !== firstId) {
						throw new Error('Only the first chapter should be requested');
					}
					reads++;
					return reads === 1 ? firstRead.promise : bodyWithText('Retried first chapter');
				default:
					throw new Error(`Unexpected command: ${command}`);
			}
		});
		await page.goto('/');
		await setPluginEnabled(page, 'Project Outline', false);
		const { workspace, outline, editor, chapterEditor, button } = ui(page);
		await chooseFile(page, 'Open Project…');
		await expect.poll(() => chapterReads(calls)).toEqual([firstId]);
		await expect(outline).toHaveCount(0);
		const retry = button('Retry chapter load');
		if (outcome === 'failed') {
			firstRead.reject(new Error('The first chapter read failed.'));
			await expect(workspace.getByRole('alert')).toContainText('The first chapter read failed.');
		} else {
			await button('Cancel loading').click();
			await expectFileEnabled(page, 'Close Project', false);
			expect(chapterReads(calls)).toEqual([firstId]);
			firstRead.resolve(bodyWithText('Canceled body must not mount'));
		}
		await expect(retry).toBeEnabled();
		await expect(
			workspace.getByRole('heading', { name: original.title, exact: true }),
		).toBeVisible();
		await expect(editor).toHaveCount(0);
		await expect(chapterEditor).toHaveCount(0);
		await expectFileEnabled(page, 'Open Project…', false);
		await retry.click();
		await expectManuscript(page);
		await expect(editor.locator('p')).toHaveText('Retried first chapter');
		await expect(retry).toHaveCount(0);
		expect(calls.map(({ command }) => command)).toEqual([
			'local_project_open',
			'local_project_chapter',
			'local_project_chapter',
		]);
		expect(chapterReads(calls)).toEqual([firstId, firstId]);
	});
}

test('Add Chapter inserts after the current chapter without reading its neighbor, and Undo and Redo preserve its identity', async ({
	page,
}) => {
	const calls = await mockDesktop(page, ({ command, args }) => {
		switch (command) {
			case 'local_project_open':
				return incrementalProject;
			case 'local_project_chapter':
				return incrementalBody(args?.id);
			case 'local_project_save':
				return receipt;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	const { editor, chapter } = await openIncrementalProject(page);
	const { workspace, outline, button } = ui(page);
	const titles = incrementalProject.chapters.map(({ title }) => title);
	await editor.focus();
	await page.keyboard.press('ArrowRight');
	await button('Add Chapter').click();
	await expect(outline.getByRole('listitem')).toHaveText([
		titles[0],
		'Chapter 7',
		...titles.slice(1),
	]);
	await expect(chapter(7)).toHaveAttribute('aria-current', 'true');
	await expect(editor).toBeFocused();
	await expect(editor.locator('p')).toHaveText(['Text 1.', '']);
	expect(chapterReads(calls)).toEqual([firstId]);
	await page.keyboard.insertText('New chapter body');
	await editor.press('ControlOrMeta+z');
	await expect(editor.locator('p')).toHaveText(['Text 1.', '']);
	await editor.press('ControlOrMeta+z');
	await expect(outline.getByRole('listitem')).toHaveText(titles);
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	await expect.poll(() => page.evaluate(() => window.getSelection()?.focusOffset)).toBe(1);
	await editor.press('ControlOrMeta+Shift+z');
	await editor.press('ControlOrMeta+Shift+z');
	await expect(editor.locator('p')).toHaveText(['Text 1.', 'New chapter body']);
	await chapter(1).click();
	await chapter(7).click();
	await expect(chapter(7)).toHaveAttribute('aria-current', 'true');
	await button('Move Up').click();
	await expectChapterOrder(outline, [7, 1, 2, 3, 4, 5, 6]);
	await expect(editor.locator('p')).toHaveText(['New chapter body', 'Text 1.']);
	await expect(chapter(7)).toHaveAttribute('aria-current', 'true');
	await editor.press('ControlOrMeta+z');
	await expectChapterOrder(outline, [1, 7, 2, 3, 4, 5, 6]);
	expect(chapterReads(calls)).toEqual([firstId]);
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [saved] = savedCaptures(calls);
	const added = saved.chapters[1];
	expect(added).toEqual({ id: expect.stringMatching(/^[a-f0-9]{32}$/), title: 'Chapter 7' });
	expect(saved.chapters).toEqual([
		incrementalProject.chapters[0],
		added,
		...incrementalProject.chapters.slice(1),
	]);
	expect(saved.edits).toEqual([{ id: added.id, document: bodyWithText('New chapter body') }]);
	expect(saved.retiredChapterIds).toBeUndefined();

	await chapter(2).click();
	await expect(editor.locator('p')).toHaveText(['Text 1.', 'New chapter body', 'Text 2.']);
	expect(chapterReads(calls)).toEqual([firstId, secondId]);
	await editor.press('ControlOrMeta+z');
	await editor.press('ControlOrMeta+z');
	await expect(outline.getByRole('listitem')).toHaveText(titles);
	await expect(editor.locator('p')).toHaveText(['Text 1.', 'Text 2.']);
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [, retired] = savedCaptures(calls);
	expect(retired.retiredChapterIds).toEqual([added.id]);
	expect(retired.edits).toEqual([]);
	await editor.press('ControlOrMeta+Shift+z');
	await editor.press('ControlOrMeta+Shift+z');
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [, , restored] = savedCaptures(calls);
	expect(restored.chapters[1]).toEqual(added);
	expect(restored.edits).toEqual(saved.edits);
});

test('Rename Chapter preserves the caret and its Undo remains tied to the chapter after prepending', async ({
	page,
}) => {
	const calls = await mockDesktop(page, ({ command, args }) => {
		switch (command) {
			case 'local_project_open':
				return incrementalProject;
			case 'local_project_chapter':
				return incrementalBody(args?.id);
			case 'local_project_save':
				return receipt;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	const { editor, chapter } = await openIncrementalProject(page);
	const { workspace, outline, button } = ui(page);
	await chapter(4).click();
	await expect(editor.locator('p')).toHaveText(['Text 4.']);
	await editor.focus();
	await page.keyboard.press('ArrowRight');
	await page.keyboard.press('ArrowRight');
	await button('Rename Chapter').click();
	await outline.getByLabel('Chapter title').fill('A new title');
	await button('Apply Name').click();
	const renamed = button('A new title');
	await expect(renamed).toHaveAttribute('aria-current', 'true');
	await expect(editor).toBeFocused();
	await expect.poll(() => page.evaluate(() => window.getSelection()?.focusOffset)).toBe(2);
	await expect(editor.locator('p')).toHaveText(['Text 4.']);
	expect(chapterReads(calls)).toEqual([firstId, incrementalProject.chapters[3].id]);
	await chapter(2).click();
	await expect(editor.locator('p')).toHaveText(['Text 2.', 'Text 3.', 'Text 4.']);
	await editor.press('ControlOrMeta+z');
	await expect(chapter(4)).toHaveAttribute('aria-current', 'true');
	await expect(renamed).toHaveCount(0);
	await expect.poll(() => page.evaluate(() => window.getSelection()?.focusOffset)).toBe(2);
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	await editor.press('ControlOrMeta+Shift+z');
	await expect(renamed).toBeVisible();
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [saved] = savedCaptures(calls);
	const originalChapters = incrementalProject.chapters;
	expect(saved.chapters).toEqual(
		originalChapters.map((chapter, index) =>
			index === 3 ? { ...chapter, title: 'A new title' } : chapter,
		),
	);
	expect(saved.edits).toEqual([]);
	expect(saved.retiredChapterIds).toBeUndefined();
});

function mockIncrementalReorder(page: Page, read: (id: unknown) => string | Promise<string>) {
	return mockDesktop(page, ({ command, args }) => {
		switch (command) {
			case 'local_project_open':
				return incrementalProject;
			case 'local_project_chapter':
				return read(args?.id);
			case 'local_project_save':
				return receipt;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
}

function expectChapterOrder(outline: Locator, numbers: number[]) {
	const buttons = outline.getByRole('listitem').getByRole('button', { name: /^Chapter \d+$/ });
	return expect(buttons).toHaveText(numbers.map((number) => `Chapter ${number}`));
}

async function dragChapter(
	page: Page,
	outline: Locator,
	from: number,
	to: number,
	placement: 'before' | 'after',
	whileDragging?: () => Promise<void>,
): Promise<void> {
	const rows = outline.getByRole('listitem');
	const source = page.getByRole('button', { name: `Chapter ${from}`, exact: true });
	const sourceRow = rows.filter({ has: source });
	const handle = sourceRow.locator('[draggable="true"]');
	const target = page.getByRole('button', { name: `Chapter ${to}`, exact: true });
	const row = rows.filter({ has: target });
	await handle.hover();
	const origin = await handle.boundingBox();
	const index = await row.evaluate((element) =>
		Array.from(element.parentElement!.children).indexOf(element),
	);
	if (!origin || index < 0) {
		throw new Error('The source or destination chapter is not available');
	}
	const slot = index + (placement === 'after' ? 1 : 0);
	const dropArea = outline.locator(`[data-drop-slot="${slot}"]`);
	await page.mouse.down();
	try {
		await page.mouse.move(origin.x + origin.width / 2 + 8, origin.y + origin.height / 2 - 6);
		await expect(dropArea).toBeVisible();
		const destination = await dropArea.boundingBox();
		if (!destination) {
			throw new Error('The destination chapter drop zone is not visible');
		}
		const x = destination.x + destination.width / 2;
		const y = destination.y + destination.height / 2;
		await page.mouse.move(x, y);
		await page.mouse.move(x + 1, y);
		await whileDragging?.();
	} finally {
		await page.mouse.up();
	}
}

async function expectOutlineDropFeedback(outline: Locator): Promise<void> {
	const slots = outline.locator('[data-drop-slot]');
	await expect(slots).toHaveCount(5);
	await expect(outline.locator('[data-drop-slot="3"], [data-drop-slot="4"]')).toHaveCount(0);
	const hovered = outline.locator('[data-drop-slot="1"]');
	await expect(hovered).toHaveCSS('transition-property', 'block-size, background-color');
	await expect(hovered).toHaveCSS('background-color', 'rgb(37, 99, 235)');
	const idle = outline.locator('[data-drop-slot="0"]');
	await expect(idle).toHaveCSS('border-top-color', 'rgb(37, 99, 235)');
	const idleHeight = await idle.evaluate((slot) => slot.getBoundingClientRect().height);
	expect(idleHeight).toBeGreaterThanOrEqual(8);
	await expect
		.poll(() => hovered.evaluate((slot) => slot.getBoundingClientRect().height))
		.toBeGreaterThan(idleHeight * 2);
}

function manuscriptSelection(editor: Locator) {
	return editor.evaluate((element) => {
		const selection = window.getSelection();
		return {
			anchorText: selection?.anchorNode?.textContent,
			anchorOffset: selection?.anchorOffset,
			focusText: selection?.focusNode?.textContent,
			focusOffset: selection?.focusOffset,
			inEditor: element.contains(selection?.focusNode ?? null),
		};
	});
}

function expectSaveCapture(
	capture: SaveArgs,
	chapters: SaveArgs['chapters'],
	edits: SaveArgs['edits'],
) {
	expect(capture).toEqual({
		attempt: expect.any(String),
		baseCommit: incrementalProject.commit,
		chapters,
		edits,
	});
}

test('scrolling up from a short chapter loads the previous body without shifting the text', async ({
	page,
}) => {
	const [first, , third, fourth] = incrementalProject.chapters;
	const previous = Promise.withResolvers<string>();
	const calls = await mockIncrementalReorder(page, (id) =>
		id === third.id ? previous.promise : incrementalBody(id),
	);
	const { editor, chapter } = await openIncrementalProject(page);
	const { workspace, button } = ui(page);
	await chapter(4).click();
	const reading = editor.getByText('Text 4.', { exact: true });
	await expect(reading).toBeVisible();
	const topInViewport = () =>
		reading.evaluate((paragraph) => {
			const viewport = paragraph.closest('.viewport')!;
			return paragraph.getBoundingClientRect().top - viewport.getBoundingClientRect().top;
		});
	const before = await topInViewport();
	await reading.hover();
	await page.mouse.wheel(0, -80);
	await expect(button('Cancel loading')).toBeVisible();
	await expect.poll(() => chapterReads(calls)).toEqual([first.id, fourth.id, third.id]);
	await expect(workspace.getByText('Loading chapter…', { exact: true })).toBeVisible();
	await expect(workspace.getByText('0 of 1 chapters loaded', { exact: true })).toBeVisible();
	await expect(editor.locator('p')).toHaveText(['Text 4.']);
	previous.resolve(incrementalBody(third.id));
	await expect(editor.locator('p')).toHaveText(['Text 3.', 'Text 4.']);
	await expect.poll(async () => Math.abs((await topInViewport()) - before)).toBeLessThan(2);
	await expect(chapter(4)).toHaveAttribute('aria-current', 'true');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	expect(chapterReads(calls)).toEqual([first.id, fourth.id, third.id]);
});

test('the default manuscript reopens a drag-saved outline without writing body edits', async ({
	page,
}) => {
	let savedProject = incrementalProject;
	const calls = await mockDesktop(page, ({ command, args }) => {
		switch (command) {
			case 'local_project_open':
				return savedProject;
			case 'local_project_chapter':
				return incrementalBody(args?.id);
			case 'local_project_save': {
				const { chapters } = args as SaveArgs;
				savedProject = { ...savedProject, chapters, commit: receipt.commit };
				return receipt;
			}
			case 'local_project_close':
				return;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	const { editor, chapter } = await openIncrementalProject(page);
	const { workspace, outline } = ui(page);
	const [first, second, ...rest] = incrementalProject.chapters;
	await expect(editor.locator('p')).toHaveText('Text 1.');
	await expectChapterOrder(outline, [1, 2, 3, 4, 5, 6]);
	await dragChapter(page, outline, 2, 1, 'before');
	await expectChapterOrder(outline, [2, 1, 3, 4, 5, 6]);
	await expect(editor.locator('p')).toHaveText(['Text 2.', 'Text 1.']);
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const captures = savedCaptures(calls);
	expect(captures).toHaveLength(1);
	expectSaveCapture(captures[0], [second, first, ...rest], []);
	expect(chapterReads(calls)).toEqual([first.id, second.id]);

	await chooseFile(page, 'Close Project');
	await expect(editor).toHaveCount(0);
	await chooseFile(page, 'Open Project…');
	await expectManuscript(page);
	await expectChapterOrder(outline, [2, 1, 3, 4, 5, 6]);
	await expect(chapter(2)).toHaveAttribute('aria-current', 'true');
	await expect(editor.locator('p')).toHaveText('Text 2.');
	expect(chapterReads(calls)).toEqual([first.id, second.id, second.id]);
	await chapter(1).click({ modifiers: ['Shift'] });
	await expect(editor.locator('p')).toHaveText(['Text 2.', 'Text 1.']);
	expect(chapterReads(calls)).toEqual([first.id, second.id, second.id, first.id]);
	const fileCommands = calls
		.map(({ command }) => command)
		.filter((command) => command !== 'local_project_chapter');
	expect(fileCommands).toEqual([
		'local_project_open',
		'local_project_save',
		'local_project_close',
		'local_project_open',
	]);
});

test('Move Down preserves a caret and is one Undo action even after prepending chapters', async ({
	page,
}) => {
	const calls = await mockIncrementalReorder(page, incrementalBody);
	const { editor, chapter } = await openIncrementalProject(page);
	const { workspace, outline, button } = ui(page);
	const [first, second, third, fourth, fifth, sixth] = incrementalProject.chapters;
	const paragraphs = editor.locator('p');
	await chapter(4).click();
	await expect(paragraphs).toHaveText(['Text 4.']);
	await editor.focus();
	await page.keyboard.press('ArrowRight');
	await page.keyboard.press('ArrowRight');
	const caret = {
		anchorText: 'Text 4.',
		anchorOffset: 2,
		focusText: 'Text 4.',
		focusOffset: 2,
		inEditor: true,
	};
	await expect.poll(() => manuscriptSelection(editor)).toEqual(caret);

	await button('Move Down').click();
	await expectChapterOrder(outline, [1, 2, 3, 5, 4, 6]);
	await expect(paragraphs).toHaveText(['Text 5.', 'Text 4.']);
	await expect(chapter(4)).toHaveAttribute('aria-current', 'true');
	await expect(editor).toBeFocused();
	await expect.poll(() => manuscriptSelection(editor)).toEqual(caret);
	await chapter(2).click();
	await expect(paragraphs).toHaveText(['Text 2.', 'Text 3.', 'Text 5.', 'Text 4.']);
	await editor.press('ControlOrMeta+z');
	await expectChapterOrder(outline, [1, 2, 3, 4, 5, 6]);
	await expect(paragraphs).toHaveText(['Text 2.', 'Text 3.', 'Text 4.', 'Text 5.']);
	await expect(chapter(4)).toHaveAttribute('aria-current', 'true');
	await expect.poll(() => manuscriptSelection(editor)).toEqual(caret);
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	await editor.press('ControlOrMeta+Shift+z');
	await expectChapterOrder(outline, [1, 2, 3, 5, 4, 6]);
	await expect(paragraphs).toHaveText(['Text 2.', 'Text 3.', 'Text 5.', 'Text 4.']);
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [saved] = savedCaptures(calls);
	expectSaveCapture(saved, [first, second, third, fifth, fourth, sixth], []);
	expect(chapterReads(calls)).toEqual([first.id, fourth.id, fifth.id, second.id, third.id]);
});

test('native outline drag loads only the moved span and saves only the edited body', async ({
	page,
}) => {
	const [first, second, third, fourth, fifth, sixth] = incrementalProject.chapters;
	const secondRead = Promise.withResolvers<string>();
	const fourthRead = Promise.withResolvers<string>();
	const calls = await mockIncrementalReorder(page, (id) => {
		if (id === second.id) {
			return secondRead.promise;
		}
		if (id === fourth.id) {
			return fourthRead.promise;
		}
		return incrementalBody(id);
	});
	const { editor, chapter } = await openIncrementalProject(page);
	const { workspace, outline, button } = ui(page);
	const paragraphs = editor.locator('p');
	await expect(paragraphs).toHaveText(['Text 1.']);
	await expect(outline.locator('[data-drop-slot]')).toHaveCount(0);
	const firstRow = outline.getByRole('listitem').first();
	const firstTitle = firstRow.getByRole('button');
	const idle = await firstRow.boundingBox();
	const buttonBounds = await firstTitle.boundingBox();
	if (!idle || !buttonBounds) {
		throw new Error('Expected a visible chapter row');
	}
	expect(idle.height).toBeLessThan(buttonBounds.height + 8);
	await dragChapter(page, outline, 4, 1, 'after', async () => {
		await expectOutlineDropFeedback(outline);
		const duringDrag = await firstRow.boundingBox();
		expect(duringDrag?.height).toBeGreaterThan(idle.height);
	});
	await expect(outline.locator('[data-drop-slot]')).toHaveCount(0);
	await expect(button('Cancel loading')).toBeVisible();
	await expect.poll(() => chapterReads(calls)).toEqual([first.id, second.id]);
	const loading = workspace.getByText('Loading chapters for move…', { exact: true });
	const progress = workspace.getByRole('progressbar', {
		name: 'Chapter bodies loaded',
		exact: true,
	});
	await expect(loading).toBeVisible();
	await expect(progress).toBeVisible();
	await expect(workspace.getByText('0 of 3 chapters loaded', { exact: true })).toBeVisible();
	await expectChapterOrder(outline, [1, 2, 3, 4, 5, 6]);
	await expect(paragraphs).toHaveText(['Text 1.']);
	await expect(chapter(1)).toHaveAttribute('aria-current', 'true');
	secondRead.resolve(incrementalBody(second.id));
	await expect.poll(() => chapterReads(calls)).toEqual([first.id, second.id, third.id, fourth.id]);
	await expect(workspace.getByText('2 of 3 chapters loaded', { exact: true })).toBeVisible();
	await expectChapterOrder(outline, [1, 2, 3, 4, 5, 6]);
	await expect(paragraphs).toHaveText(['Text 1.']);
	fourthRead.resolve(secondBody);

	await expectChapterOrder(outline, [1, 4, 2, 3, 5, 6]);
	await expect(loading).toBeHidden();
	await expect(progress).toBeHidden();
	await expect(paragraphs).toHaveText([
		'Text 1.',
		'Second chapter',
		'After the break',
		'Text 2.',
		'Text 3.',
	]);
	await expect(chapter(4)).toHaveAttribute('aria-current', 'true');
	await expect(editor).toBeFocused();
	await expect
		.poll(() => manuscriptSelection(editor))
		.toMatchObject({
			focusText: 'Second chapter',
			inEditor: true,
		});
	await chapter(4).click();
	await page.keyboard.press('ArrowRight');
	await page.keyboard.press('ArrowRight');
	await page.keyboard.press('Shift+ArrowRight');
	const selected = await manuscriptSelection(editor);
	expect(selected).toEqual({
		anchorText: 'Second chapter',
		anchorOffset: 2,
		focusText: 'Second chapter',
		focusOffset: 3,
		inEditor: true,
	});
	await page.keyboard.insertText('X');
	const edited = {
		...afterBoundary,
		content: [{ ...afterBoundary.content[0], text: 'SeXond chapter' }],
	};
	await expect(editor.locator('em')).toHaveText('SeXond chapter');
	await page.keyboard.press('Shift+ArrowLeft');
	const editedSelection = {
		anchorText: 'SeXond chapter',
		anchorOffset: 3,
		focusText: 'SeXond chapter',
		focusOffset: 2,
		inEditor: true,
	};
	await expect.poll(() => manuscriptSelection(editor)).toEqual(editedSelection);
	await dragChapter(page, outline, 4, 6, 'before');
	await expectChapterOrder(outline, [1, 2, 3, 5, 4, 6]);
	await expect(paragraphs).toHaveText([
		'Text 1.',
		'Text 2.',
		'Text 3.',
		'Text 5.',
		'SeXond chapter',
		'After the break',
	]);
	await expect(editor).toBeFocused();
	await expect.poll(() => manuscriptSelection(editor)).toEqual(editedSelection);
	await editor.press('ControlOrMeta+z');
	await expectChapterOrder(outline, [1, 4, 2, 3, 5, 6]);
	await expect(editor.locator('em')).toHaveText('SeXond chapter');
	await editor.press('ControlOrMeta+z');
	await expect(editor.locator('em')).toHaveText('Second chapter');
	await expectChapterOrder(outline, [1, 4, 2, 3, 5, 6]);
	await editor.press('ControlOrMeta+Shift+z');
	await expect(editor.locator('em')).toHaveText('SeXond chapter');
	await editor.press('ControlOrMeta+Shift+z');
	await expectChapterOrder(outline, [1, 2, 3, 5, 4, 6]);
	await expect(editor.locator('[data-authored-page-break]')).toHaveCount(1);
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [saved] = savedCaptures(calls);
	const document = JSON.stringify({ type: 'doc', content: [edited, explicitBreak, tail] });
	expectSaveCapture(
		saved,
		[first, second, third, fifth, fourth, sixth],
		[{ id: fourth.id, document }],
	);
	expect(chapterReads(calls)).toEqual([first.id, second.id, third.id, fourth.id, fifth.id]);
});

for (const outcome of ['canceled', 'failed'] as const) {
	test(`a ${outcome} outline move leaves the mounted manuscript and outline unchanged`, async ({
		page,
	}) => {
		const [first, second, third] = incrementalProject.chapters;
		const heldRead = Promise.withResolvers<string>();
		const calls = await mockIncrementalReorder(page, (id) =>
			id === third.id ? heldRead.promise : incrementalBody(id),
		);
		const { editor, chapter } = await openIncrementalProject(page);
		const { workspace, outline, button } = ui(page);
		const paragraphs = editor.locator('p');
		await expect(paragraphs).toHaveText(['Text 1.']);
		await paragraphs.evaluate((element) => Reflect.set(element, 'originalMoveTestParagraph', true));
		await dragChapter(page, outline, 4, 1, 'before');
		const cancel = button('Cancel loading');
		await expect(cancel).toBeVisible();
		await expect.poll(() => chapterReads(calls)).toEqual([first.id, second.id, third.id]);
		await expectChapterOrder(outline, [1, 2, 3, 4, 5, 6]);
		await expect(paragraphs).toHaveText(['Text 1.']);
		if (outcome === 'canceled') {
			await cancel.click();
			await expect(cancel).toBeHidden();
			await expect(button('Move Down')).toBeDisabled();
			heldRead.resolve(bodyWithText('This late response must not mount.'));
		} else {
			heldRead.reject(new Error('Reorder chapter read refused.'));
			await expect(workspace.getByRole('alert')).toContainText('Reorder chapter read refused.');
		}
		await expect(cancel).toBeHidden();
		await expect(button('Move Down')).toBeEnabled();
		await expectChapterOrder(outline, [1, 2, 3, 4, 5, 6]);
		await expect(chapter(1)).toHaveAttribute('aria-current', 'true');
		await expect(paragraphs).toHaveText(['Text 1.']);
		expect(
			await paragraphs.evaluate((element) => Reflect.get(element, 'originalMoveTestParagraph')),
		).toBe(true);
		await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
		expect(chapterReads(calls)).toEqual([first.id, second.id, third.id]);
	});
}

test('Move Up keeps the new first chapter identity through copy and a full body replacement', async ({
	page,
}) => {
	const calls = await mockIncrementalReorder(page, incrementalBody);
	const { editor, chapter } = await openIncrementalProject(page);
	const { workspace, outline, button } = ui(page);
	const [first, second, ...rest] = incrementalProject.chapters;
	const paragraphs = editor.locator('p');
	await chapter(2).click();
	await expect(paragraphs).toHaveText(['Text 2.']);
	await button('Move Up').click();
	await expectChapterOrder(outline, [2, 1, 3, 4, 5, 6]);
	await expect(paragraphs).toHaveText(['Text 2.', 'Text 1.']);
	await expect(button('Move Up')).toBeDisabled();
	await expect(chapter(2)).toHaveAttribute('aria-current', 'true');
	await expect(editor.getByRole('separator', { name: 'Chapter boundary' })).toHaveCount(1);
	await editor.press('Backspace');
	await page.keyboard.insertText('Start ');
	await expect(paragraphs).toHaveText(['Start Text 2.', 'Text 1.']);
	await editor.press('ControlOrMeta+z');
	await expect(paragraphs).toHaveText(['Text 2.', 'Text 1.']);

	await editor.press('ControlOrMeta+a');
	const copied = await collectClipboard(editor, 'copy');
	expect(copied.text).toMatch(/^Text 2\.\s+Text 1\.$/);
	expect(copied.html).toContain('Text 2.');
	expect(copied.html).not.toContain('data-chapter-boundary');

	await editor.press('Backspace');
	await expect(paragraphs).toHaveText(['']);
	await expectChapterOrder(outline, [2, 3, 4, 5, 6]);
	await expect(chapter(2)).toHaveAttribute('aria-current', 'true');
	await editor.press('ControlOrMeta+z');
	await expect(paragraphs).toHaveText(['Text 2.', 'Text 1.']);
	await editor.press('ControlOrMeta+a');
	await page.keyboard.insertText('Whole manuscript replacement.');
	await expect(paragraphs).toHaveText(['Whole manuscript replacement.']);
	await expectChapterOrder(outline, [2, 3, 4, 5, 6]);
	await editor.press('ControlOrMeta+z');
	await expect(paragraphs).toHaveText(['Text 2.', 'Text 1.']);

	await editor.evaluate((element) => {
		const text = element.querySelector('p')?.firstChild;
		if (!(text instanceof Text)) {
			throw new Error('The leading chapter must contain a text paragraph');
		}
		window.getSelection()?.setBaseAndExtent(element, 0, text, text.length);
	});
	await page.keyboard.insertText('Replacement for Chapter 2.');
	await expect(paragraphs).toHaveText(['Replacement for Chapter 2.', 'Text 1.']);
	await expectChapterOrder(outline, [2, 1, 3, 4, 5, 6]);
	await expect(chapter(2)).toHaveAttribute('aria-current', 'true');
	await editor.press('ControlOrMeta+z');
	await expect(paragraphs).toHaveText(['Text 2.', 'Text 1.']);
	await expectChapterOrder(outline, [2, 1, 3, 4, 5, 6]);
	await editor.press('ControlOrMeta+Shift+z');
	await expect(paragraphs).toHaveText(['Replacement for Chapter 2.', 'Text 1.']);
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [saved] = savedCaptures(calls);
	expectSaveCapture(
		saved,
		[second, first, ...rest],
		[{ id: second.id, document: bodyWithText('Replacement for Chapter 2.') }],
	);
});

test('replacing a divider and an explicit break with a page break merges chapters in one Undo step', async ({
	page,
}) => {
	const outside = {
		type: 'paragraph',
		content: [{ type: 'text', text: 'Keep this break outside the selection.' }],
	};
	const secondWithBreaks = JSON.stringify({
		type: 'doc',
		content: [afterBoundary, explicitBreak, tail, explicitBreak, outside],
	});
	const calls = await mockDesktop(page, ({ command, args }) => {
		switch (command) {
			case 'local_project_open':
				return incrementalProject;
			case 'local_project_chapter':
				return args?.id === firstId
					? firstBody
					: args?.id === secondId
						? secondWithBreaks
						: incrementalBody(args?.id);
			case 'local_project_save':
				return receipt;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	const { editor, chapter } = await openIncrementalProject(page);
	const { workspace } = ui(page);
	await chapter(2).click({ modifiers: ['Shift'] });
	await expect(editor.locator('em')).toHaveText('Second chapter');
	const originalSelection = await editor.evaluate((element) => {
		const start = element.querySelector('strong')?.firstChild;
		const end = element.querySelectorAll('p')[2]?.firstChild;
		if (!start || !end) {
			throw new Error('Expected the two selection endpoints');
		}
		const selection = window.getSelection()!;
		selection.setBaseAndExtent(start, 6, end, 6);
		return selection.toString();
	});
	expect(originalSelection).toContain('Second chapter');
	await pasteHtml(editor, '<hr data-authored-page-break>');
	await expect(chapter(2)).toHaveCount(0);
	await expect(editor.locator('p')).toHaveText(['First ', 'the break', outside.content[0].text]);
	await expect(editor.locator('[data-authored-page-break]')).toHaveCount(2);
	await editor.press('ControlOrMeta+z');
	await expect(chapter(2)).toBeVisible();
	await expect(editor.locator('em')).toHaveText('Second chapter');
	await expect
		.poll(() => page.evaluate(() => window.getSelection()?.toString()))
		.toBe(originalSelection);
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	await editor.press('ControlOrMeta+Shift+z');
	await expect(chapter(2)).toHaveCount(0);
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [capture] = savedCaptures(calls);
	expect(capture.retiredChapterIds).toEqual([secondId]);
	expect(capture.chapters).toEqual(incrementalProject.chapters.filter(({ id }) => id !== secondId));
	expect(capture.edits.map(({ id }) => id)).toEqual([firstId]);
	expect(JSON.parse(capture.edits[0].document).content).toEqual([
		{ type: 'paragraph', content: [{ ...beforeMerge.content[0], text: 'First ' }] },
		explicitBreak,
		{ type: 'paragraph', content: [{ type: 'text', text: 'the break' }] },
		explicitBreak,
		outside,
	]);
});

test('a plain jump after editing preserves the mounted manuscript and saves only the changed body', async ({
	page,
}) => {
	const heldRead = Promise.withResolvers<string>();
	const [first, second, third, fourth, fifth] = incrementalProject.chapters;
	const calls = await mockDesktop(page, ({ command, args }) => {
		switch (command) {
			case 'local_project_open':
				return incrementalProject;
			case 'local_project_chapter':
				return args?.id === third.id ? heldRead.promise : incrementalBody(args?.id);
			case 'local_project_save':
				return receipt;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	const { editor, chapter } = await openIncrementalProject(page);
	const { workspace } = ui(page);
	await chapter(2).click();
	await expect(editor.locator('p')).toHaveText(['Text 2.']);
	await editor.evaluate((element) => Reflect.set(element, 'jumpTestMount', true));
	await editor.fill('Unsaved Chapter 2');
	await chapter(5).click();
	await expect(workspace.getByText('Loading chapters for jump…', { exact: true })).toBeVisible();
	await expect(workspace.getByText('0 of 3 chapters loaded', { exact: true })).toBeVisible();
	await expect.poll(() => chapterReads(calls)).toEqual([first.id, second.id, third.id]);
	await expect(editor.locator('p')).toHaveText(['Unsaved Chapter 2']);
	await expect(chapter(2)).toHaveAttribute('aria-current', 'true');
	heldRead.resolve(incrementalBody(third.id));
	await expect(chapter(5)).toHaveAttribute('aria-current', 'true');
	await expect(editor.locator('p')).toHaveText([
		'Unsaved Chapter 2',
		'Text 3.',
		'Text 4.',
		'Text 5.',
	]);
	await expect(editor).toBeFocused();
	expect(await editor.evaluate((element) => Reflect.get(element, 'jumpTestMount'))).toBe(true);
	expect(chapterReads(calls)).toEqual([first.id, second.id, third.id, fourth.id, fifth.id]);
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [capture] = savedCaptures(calls);
	expect(capture.chapters).toEqual(incrementalProject.chapters);
	expect(capture.retiredChapterIds).toBeUndefined();
	expect(capture.edits).toEqual([{ id: second.id, document: bodyWithText('Unsaved Chapter 2') }]);
});

test('incremental manuscript saves a wide merge without reading or retiring chapters outside it', async ({
	page,
}) => {
	const pendingSave = Promise.withResolvers<void>();
	const calls = await mockDesktop(page, async ({ command, args }) => {
		switch (command) {
			case 'local_project_open':
				return incrementalProject;
			case 'local_project_chapter':
				return incrementalBody(args?.id);
			case 'local_project_save':
				await pendingSave.promise;
				return receipt;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	const { editor, chapter } = await openIncrementalProject(page);
	const { workspace } = ui(page);
	const [first, second, third, fourth, fifth, sixth] = incrementalProject.chapters;
	await expect(editor.locator('p')).toHaveText(['Text 1.']);
	expect(chapterReads(calls)).toEqual([first.id]);
	await expect(chapter(1)).toHaveAttribute('aria-current', 'true');
	await chapter(5).click();
	await expect(editor.locator('p')).toHaveText(['Text 5.']);
	await expect(chapter(5)).toHaveAttribute('aria-current', 'true');
	expect(chapterReads(calls)).toEqual([first.id, fifth.id]);
	await chapter(3).click({ modifiers: ['Shift'] });
	await expect(editor.locator('p')).toHaveText(['Text 3.', 'Text 4.', 'Text 5.']);
	await expect
		.poll(() => page.evaluate(() => window.getSelection()?.toString().trim()))
		.toBe('Text 4.');
	expect(chapterReads(calls)).toEqual([first.id, fifth.id, third.id, fourth.id]);
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	await expect(chapter(3)).toHaveAttribute('aria-current', 'true');
	await expect(ui(page).button('Move Up')).toBeEnabled();
	await editor.evaluate((element) => Reflect.set(element, 'outlineTestMount', true));
	await setPluginEnabled(page, 'Project Outline', false);
	await expect(ui(page).outline).toHaveCount(0);
	await editor.focus();
	await expect
		.poll(() => page.evaluate(() => window.getSelection()?.toString().trim()))
		.toBe('Text 4.');
	expect(await editor.evaluate((element) => Reflect.get(element, 'outlineTestMount'))).toBe(true);

	await page.keyboard.insertText('Joined. ');
	await expect(editor.locator('p')).toHaveText(['Text 3.Joined. Text 5.']);
	await setPluginEnabled(page, 'Project Outline', true);
	await expect(chapter(4)).toHaveCount(0);
	await expect(chapter(3)).toHaveAttribute('aria-current', 'true');
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('Saving…', { exact: true })).toBeVisible();
	await expect(chapter(6)).toBeDisabled();
	await expect.poll(() => savedCaptures(calls).length).toBe(1);
	const [merge] = savedCaptures(calls);
	expect(merge).toMatchObject({
		baseCommit: incrementalProject.commit,
		chapters: [first, second, third, sixth],
		retiredChapterIds: [fourth.id, fifth.id],
		edits: [{ id: third.id, document: bodyWithText('Text 3.Joined. Text 5.') }],
	});

	await editor.focus();
	await page.keyboard.press('ControlOrMeta+z');
	await expect(editor.locator('p')).toHaveText(['Text 3.', 'Text 4.', 'Text 5.']);
	pendingSave.resolve();
	await expect(chapter(6)).toBeEnabled();
	await expectFileEnabled(page, 'Save Project', true);
	await chooseFile(page, 'Save Project');
	await expect(workspace.getByText('There are no unsaved edits.')).toBeVisible();
	const [, restored] = savedCaptures(calls);
	expect(restored).toMatchObject({
		baseCommit: receipt.commit,
		chapters: incrementalProject.chapters,
	});
	expect(restored.retiredChapterIds).toBeUndefined();
	const restoredEdits = restored.edits.toSorted((left, right) => left.id.localeCompare(right.id));
	expect(restoredEdits).toEqual(
		[third, fourth, fifth].map(({ id }) => ({ id, document: incrementalBody(id) })),
	);
	expect(chapterReads(calls)).toEqual([first.id, fifth.id, third.id, fourth.id]);
});

test('canceling a pending selection does not release the native read guard or admit a late body', async ({
	page,
}) => {
	const heldRead = Promise.withResolvers<string>();
	const [first, second, third, fourth] = incrementalProject.chapters;
	let secondReads = 0;
	const calls = await mockDesktop(page, ({ command, args }) => {
		switch (command) {
			case 'local_project_open':
				return incrementalProject;
			case 'local_project_chapter':
				if (args?.id === second.id) {
					secondReads++;
					if (secondReads === 1) {
						return heldRead.promise;
					}
				}
				return incrementalBody(args?.id);
			case 'local_project_save':
				return receipt;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	const { editor, chapter } = await openIncrementalProject(page);
	const { workspace, button } = ui(page);
	const loading = workspace.getByText('Loading selection…', { exact: true });
	const cancel = button('Cancel loading');
	const waiting = workspace.getByText('Waiting for the current chapter read to finish.', {
		exact: true,
	});
	await editor.fill('Keep my draft.');
	await chapter(4).click({ modifiers: ['Shift'] });
	await expect(loading).toBeVisible();
	await expect(button('Add Chapter')).toBeDisabled();
	await expect(button('Rename Chapter')).toBeDisabled();
	await expect.poll(() => secondReads).toBe(1);
	await page.keyboard.press('Delete');
	await expect(editor.locator('p')).toHaveText(['Keep my draft.']);
	await cancel.click();
	await expect(cancel).toBeHidden();
	await expect(loading).toBeHidden();
	await expect(waiting).toBeVisible();
	await expectFileEnabled(page, 'Save Project', false);
	await expectFileEnabled(page, 'Close Project', false);
	await emitExit(page);
	await expect(
		workspace.getByText('Wait for the chapter read to finish before closing.'),
	).toBeVisible();
	heldRead.resolve(bodyWithText('Obsolete response.'));
	await expectFileEnabled(page, 'Save Project', true);
	await expect(waiting).toBeHidden();
	await expect(editor.locator('p')).toHaveText(['Keep my draft.']);
	expect(chapterReads(calls)).toEqual([first.id, second.id]);
	expect(calls.some(({ command }) => command === 'local_project_close')).toBe(false);
	await chapter(4).click({ modifiers: ['Shift'] });
	await expect(editor.locator('p')).toHaveText(['Keep my draft.', 'Text 2.', 'Text 3.', 'Text 4.']);
	expect(chapterReads(calls)).toEqual([first.id, second.id, second.id, third.id, fourth.id]);
});

test('Shift-click includes destination text after a leading break and stops before a trailing break', async ({
	page,
}) => {
	const [, second, third] = incrementalProject.chapters;
	const calls = await mockDesktop(page, ({ command, args }) => {
		switch (command) {
			case 'local_project_open':
				return incrementalProject;
			case 'local_project_chapter':
				if (args?.id === second.id) {
					return JSON.stringify({ type: 'doc', content: [explicitBreak, tail, explicitBreak] });
				}
				if (args?.id === third.id) {
					return JSON.stringify({ type: 'doc', content: [explicitBreak] });
				}
				return incrementalBody(args?.id);
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	});
	const { editor, chapter } = await openIncrementalProject(page);
	const { workspace } = ui(page);
	await editor.focus();
	await page.keyboard.press('ArrowRight');
	await page.keyboard.press('ArrowRight');
	await chapter(2).click({ modifiers: ['Shift'] });
	await expect(editor.locator('p')).toHaveText(['Text 1.', 'After the break']);
	await expect
		.poll(() =>
			editor.evaluate((element) => {
				const selection = window.getSelection();
				const last = element.querySelectorAll('p')[1];
				return (
					selection?.focusNode?.parentElement === last &&
					selection.focusOffset === 'After the break'.length
				);
			}),
		)
		.toBe(true);
	await expect
		.poll(() => page.evaluate(() => window.getSelection()?.toString()))
		.toMatch(/^xt 1\.[\s\S]*After the break$/);
	expect(chapterReads(calls)).toEqual([firstId, second.id]);
	await chapter(3).click({ modifiers: ['Shift'] });
	await expect(workspace.getByRole('alert')).toContainText('needs a text block');
	await expect(editor.locator('[data-authored-page-break]')).toHaveCount(2);
	await expect
		.poll(() => page.evaluate(() => window.getSelection()?.toString()))
		.toMatch(/^xt 1\.[\s\S]*After the break$/);
});
