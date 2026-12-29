import { expect, test, type Locator, type Page } from '@playwright/test';
import { chooseFile, openFile, type Call } from './fixtures/local-project';
import {
	chapters,
	fixtureDocument,
	mockProjectHistory,
	openingText,
	projectTitle,
	revisionId,
} from './fixtures/local-project-history';
import {
	placeCaretAtParagraphStart,
	selectionOffsets,
	selectTextRange,
} from './fixtures/pagination-selection';

const root = revisionId(1);
const firstEdit = revisionId(2);
const alternate = revisionId(3);
const commands = {
	chapter: 'local_project_chapter',
	record: 'local_project_record_history',
	move: 'local_project_move_history',
	save: 'local_project_save_history',
	check: 'local_project_check_save',
};

function ui(page: Page) {
	const workspace = page.getByRole('region', { name: 'Local project workspace' });
	const outline = page.getByRole('navigation', { name: 'Project outline' });
	return {
		workspace,
		outline,
		editor: workspace.getByRole('textbox', { name: 'Paged chapter', exact: true }),
		chapter: (number: number) =>
			outline.getByRole('button', { name: `Chapter ${number}`, exact: true }),
		undo: page.getByRole('button', { name: 'Undo Revision', exact: true }),
		redo: page.getByRole('button', { name: 'Redo Revision', exact: true }),
		history: page.getByText('Revision History', { exact: true }),
		revision: (commit: string) =>
			page.getByRole('button', { name: new RegExp(`^Visit revision ${commit.slice(0, 6)}`, 'i') }),
	};
}

type ProjectUI = ReturnType<typeof ui>;

async function openProject(page: Page) {
	await chooseFile(page, 'Open Project…');
	const project = ui(page);
	await expect(project.workspace.getByRole('heading', { name: projectTitle })).toBeVisible();
	await expect(project.editor).toBeEditable();
	await expect(project.chapter(1)).toHaveAttribute('aria-current', 'true');
	return project;
}

async function jump(project: ProjectUI, chapter: number, text = openingText(chapter)) {
	await project.chapter(chapter).click();
	await expect(project.chapter(chapter)).toHaveAttribute('aria-current', 'true');
	await expect(project.editor.getByText(text, { exact: true })).toBeInViewport();
}

async function typePrefix(page: Page, editor: Locator, chapter: number, key: string) {
	const opening = editor.getByText(openingText(chapter), { exact: true });
	await opening.click();
	await placeCaretAtParagraphStart(editor, opening);
	await page.keyboard.press(key);
	await expect(editor.getByText(key + openingText(chapter), { exact: true })).toBeVisible();
}

function argsFor(calls: Call[], command: string) {
	const matching = calls.filter((call) => call.command === command);
	return matching.map(({ args }) => args);
}

function chapterReads(calls: Call[]) {
	return argsFor(calls, commands.chapter).map((args) => args?.id);
}

function historyWrites(calls: Call[]) {
	return calls.filter(({ command }) =>
		[commands.record, commands.move, commands.save, 'local_project_save'].includes(command),
	);
}

async function expectMarker(button: Locator, marker: 'Current' | 'Saved') {
	await expect
		.poll(() =>
			button.evaluate((element) => {
				const row = element.closest('li, tr, [role="listitem"]') ?? element;
				return `${element.getAttribute('aria-label') ?? ''} ${row.textContent}`;
			}),
		)
		.toMatch(new RegExp(`\\b${marker}\\b`));
}

async function rememberEditor(editor: Locator) {
	const original = await editor.elementHandle();
	return () =>
		expect.poll(() => editor.evaluate((node, handle) => node === handle, original)).toBe(true);
}

function readViewport(editor: Locator) {
	return editor.evaluate((element) => {
		let viewport = element.parentElement;
		while (viewport && !/^(auto|scroll)$/.test(getComputedStyle(viewport).overflowY)) {
			viewport = viewport.parentElement;
		}
		const selection = window.getSelection();
		const anchor = selection?.anchorNode;
		const paragraph = anchor?.parentElement?.closest('p');
		if (
			!viewport ||
			!selection?.rangeCount ||
			!anchor ||
			!paragraph ||
			!element.contains(paragraph)
		) {
			throw new Error('Expected a selection in the manuscript scroll viewport.');
		}
		const caret = selection.getRangeAt(0).getBoundingClientRect();
		const viewportTop = viewport.getBoundingClientRect().top;
		const prefix = document.createRange();
		prefix.selectNodeContents(paragraph);
		prefix.setEnd(anchor, selection.anchorOffset);
		return {
			paragraph: paragraph.textContent,
			prefix: prefix.toString(),
			collapsed: selection.isCollapsed,
			focused: document.activeElement === element,
			scrollTop: viewport.scrollTop,
			caretTop: caret.top - viewportTop,
		};
	});
}

async function expectUnchangedViewport(
	editor: Locator,
	before: Awaited<ReturnType<typeof readViewport>>,
) {
	const after = await readViewport(editor);
	expect(after).toMatchObject({
		paragraph: before.paragraph,
		prefix: before.prefix,
		collapsed: true,
		focused: true,
	});
	expect(Math.abs(after.scrollTop - before.scrollTop)).toBeLessThanOrEqual(1);
	expect(Math.abs(after.caretTop - before.caretTop)).toBeLessThanOrEqual(1);
}

const rangeFrontier = chapters.slice(0, 5).map(({ id }) => id);
const survivor = chapters[1].id;
const retired = rangeFrontier.slice(2);
const mergedOutline = [chapters[0], chapters[1], ...chapters.slice(5)];
const leftText = 'Keep left remove.';
const rightText = 'Right remove; kept.';
const tailText = 'Heading after the retained break';
const pageBreak = { type: 'pageEnd' };

function text(value: string, mark?: 'bold' | 'italic') {
	return { type: 'text', ...(mark && { marks: [{ type: mark }] }), text: value };
}

function paragraph(...content: ReturnType<typeof text>[]) {
	return { type: 'paragraph', ...(content.length > 0 && { content }) };
}

function authoredDocument(...content: object[]) {
	return JSON.stringify({ type: 'doc', content });
}

const tail = { type: 'heading', attrs: { level: 2 }, content: [text(tailText)] };
const rangeDocuments = new Map([
	[survivor, authoredDocument(paragraph(text('Keep', 'bold'), text(' left remove.')))],
	[
		chapters[2].id,
		authoredDocument(
			paragraph(text(openingText(3))),
			pageBreak,
			paragraph(text('After the cut break.')),
		),
	],
	[chapters[3].id, authoredDocument(paragraph(text(openingText(4), 'bold')))],
	[chapters[4].id, authoredDocument(paragraph(text(rightText, 'italic')), pageBreak, tail)],
]);

async function openRangeProject(page: Page) {
	const calls = await mockProjectHistory(page, { documents: rangeDocuments });
	await page.goto('/');
	const project = await openProject(page);
	await project.history.click();
	await expectMarker(project.revision(root), 'Current');
	await loadRangeChapters(project);
	const markers = project.editor.locator('[data-chapter-start]');
	await expect(markers).toHaveCount(rangeFrontier.length);
	expect(
		await markers.evaluateAll((nodes) =>
			nodes.map((node) => node.getAttribute('data-chapter-start')),
		),
	).toEqual(rangeFrontier);
	expect(chapterReads(calls)).toEqual(rangeFrontier);
	const originalBlocks = await rangeBlocks(project.editor);
	expect(originalBlocks).toHaveLength(8);
	return { calls, project, originalBlocks };
}

async function loadRangeChapters(project: ProjectUI) {
	await jump(project, 2, leftText);
	await jump(project, 3);
	await jump(project, 4);
	await jump(project, 5, rightText);
}

async function selectChapterRange(editor: Locator, endInHeading = false) {
	await editor.focus();
	const left = editor.locator('p').filter({ hasText: leftText });
	const right = endInHeading
		? editor.getByRole('heading', { name: tailText })
		: editor.locator('p').filter({ hasText: rightText });
	const start = await placeCaretAtParagraphStart(editor, left);
	const end = await placeCaretAtParagraphStart(editor, right);
	await selectTextRange(
		editor,
		end + (endInHeading ? 3 : 'Right remove; '.length),
		start + 'Keep left '.length,
	);
}

function rangeBlocks(editor: Locator) {
	const start = `[data-chapter-start="${survivor}"]`;
	const pages = editor.locator(`${start}, ${start} ~ .prosemirror-page`);
	return pages.locator(':scope > :is(p, h2, .prosemirror-page-end)').evaluateAll((blocks) => {
		return blocks.flatMap((block) => {
			if (block.classList.contains('prosemirror-page-end')) {
				return ['pageEnd'];
			}
			return block.textContent ? [`${block.tagName}:${block.innerHTML}`] : [];
		});
	});
}

async function rangeClipboard(
	editor: Locator,
	kind: 'cut' | 'paste',
	payload?: { text: string; html?: string },
) {
	return editor.evaluate(
		(element, { kind, payload }) => {
			const clipboardData = new DataTransfer();
			if (payload) {
				clipboardData.setData('text/plain', payload.text);
				if (payload.html !== undefined) {
					clipboardData.setData('text/html', payload.html);
				}
			}
			const event = new ClipboardEvent(kind, { clipboardData, bubbles: true, cancelable: true });
			element.dispatchEvent(event);
			return {
				text: clipboardData.getData('text/plain'),
				html: clipboardData.getData('text/html'),
			};
		},
		{ kind, payload },
	);
}

async function expectCutClipboard(editor: Locator) {
	const clipboard = await rangeClipboard(editor, 'cut');
	expect(clipboard.text).toBe(
		['remove.', openingText(3), 'After the cut break.', openingText(4), 'Right remove; '].join(
			'\n\n',
		),
	);
	expect(clipboard.html).toContain(`<strong>${openingText(4)}</strong>`);
	expect(clipboard.html).toContain('<em>Right remove; </em>');
	expect(clipboard.html).not.toMatch(/data-chapter-start|class="prosemirror-page[\s"]/);
	const explicitBreaks = clipboard.html.match(/class="prosemirror-page-end"/g);
	expect(explicitBreaks).toHaveLength(1);
}

async function expectOutline(project: ProjectUI, outline: typeof chapters) {
	const buttons = project.outline.getByRole('button', { name: /^Chapter \d+$/ });
	const titles = outline.map(({ title }) => title);
	await expect(buttons).toHaveText(titles);
}

const leftMark = text('Keep', 'bold');
const rightMark = text('kept.', 'italic');
const rangeEdits = [
	{
		name: 'Cut',
		apply: async (_page: Page, editor: Locator) => expectCutClipboard(editor),
		paragraphs: [paragraph(leftMark, text(' left '), rightMark)],
	},
	{
		name: 'one-key replacement',
		apply: async (page: Page) => page.keyboard.press('x'),
		paragraphs: [paragraph(leftMark, text(' left x'), rightMark)],
	},
	{
		name: 'plain paragraph Paste',
		apply: async (_page: Page, editor: Locator) =>
			rangeClipboard(editor, 'paste', { text: 'one\r\n\r\nlast:' }),
		paragraphs: [
			paragraph(leftMark, text(' left one')),
			paragraph(),
			paragraph(text('last:'), rightMark),
		],
	},
	{
		name: 'formatted paragraph Paste',
		apply: async (_page: Page, editor: Locator) =>
			rangeClipboard(editor, 'paste', {
				text: 'ink\nlast:',
				html: '<p><strong>ink</strong></p><p><em>last</em>:</p>',
			}),
		paragraphs: [
			paragraph(leftMark, text(' left '), text('ink', 'bold')),
			paragraph(text('last', 'italic'), text(':'), rightMark),
		],
	},
];

test.describe('Git-backed project Undo', () => {
	for (const edit of rangeEdits) {
		test(`${edit.name} across four loaded chapters records one merge and round-trips through Git`, async ({
			page,
		}) => {
			const { calls, project, originalBlocks } = await openRangeProject(page);
			const { editor } = project;
			await selectChapterRange(editor);
			await edit.apply(page, editor);

			await expectMarker(project.revision(firstEdit), 'Current');
			await expectOutline(project, mergedOutline);
			await expect(editor.getByText(openingText(1), { exact: true })).toBeAttached();
			await expect(editor.locator('.prosemirror-page-end')).toHaveCount(1);
			await expect(editor.getByRole('heading', { name: tailText })).toBeAttached();
			const mergedBlocks = await rangeBlocks(editor);
			expect(chapterReads(calls)).toEqual(rangeFrontier);

			await jump(project, 2, 'Keep');
			await project.undo.click();
			await expectMarker(project.revision(root), 'Current');
			await expectOutline(project, chapters);
			// Retired bodies are not included in the mock's Undo reply. Reopen them through the outline.
			await loadRangeChapters(project);
			await expect.poll(() => rangeBlocks(editor)).toEqual(originalBlocks);

			await jump(project, 2, leftText);
			await project.redo.click();
			await expectMarker(project.revision(firstEdit), 'Current');
			await expectOutline(project, mergedOutline);
			await expect.poll(() => rangeBlocks(editor)).toEqual(mergedBlocks);

			const withoutRetired = rangeFrontier.slice(0, 2);
			expect(historyWrites(calls)).toEqual([
				{
					command: commands.record,
					args: {
						baseCommit: root,
						chapters: mergedOutline,
						edits: [
							{ id: survivor, document: authoredDocument(...edit.paragraphs, pageBreak, tail) },
						],
						retiredChapterIds: retired,
					},
				},
				{
					command: commands.move,
					args: { baseCommit: firstEdit, direction: { kind: 'undo' }, loaded: withoutRetired },
				},
				{
					command: commands.move,
					args: { baseCommit: root, direction: { kind: 'redo' }, loaded: rangeFrontier },
				},
			]);
			expect(chapterReads(calls)).toEqual([...rangeFrontier, ...retired]);
		});
	}

	for (const invalid of [
		{ name: 'Cut with a heading endpoint', endInHeading: true },
		{
			name: 'Paste containing a heading',
			html: '<p>Valid paragraph</p><h2>Unsupported heading</h2>',
		},
		{
			name: 'Paste containing an explicit page break',
			html: '<p>Valid paragraph</p><div class="prosemirror-page-end"></div><p>Another paragraph</p>',
		},
	]) {
		test(`rejects ${invalid.name} across four loaded chapters without changing the revision`, async ({
			page,
		}) => {
			const { calls, project, originalBlocks } = await openRangeProject(page);
			const { editor } = project;
			await selectChapterRange(editor, invalid.endInHeading);
			const selection = await selectionOffsets(editor);
			if (invalid.html) {
				await rangeClipboard(editor, 'paste', { html: invalid.html, text: 'Valid plain fallback' });
			} else {
				expect(await rangeClipboard(editor, 'cut')).toEqual({ text: '', html: '' });
			}
			await expect(page.getByRole('alert')).toContainText('could not be verified');
			await expectOutline(project, chapters);
			await expectMarker(project.revision(root), 'Current');
			expect(await rangeBlocks(editor)).toEqual(originalBlocks);
			expect(await selectionOffsets(editor)).toEqual(selection);
			await expect(project.revision(firstEdit)).toHaveCount(0);
			expect(historyWrites(calls)).toEqual([]);
			expect(chapterReads(calls)).toEqual(rangeFrontier);
		});
	}
	test('keyboard history crosses a distant chapter jump without loading the intervening chapters', async ({
		page,
	}) => {
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const project = await openProject(page);
		const { editor } = project;
		await expect(project.outline.getByRole('button', { name: /^Chapter \d+$/ })).toHaveCount(12);
		await expect(editor.getByText(openingText(1), { exact: true })).toBeVisible();
		expect(chapterReads(calls)).toEqual([chapters[0].id]);
		await project.history.click();
		await expectMarker(project.revision(root), 'Saved');

		await jump(project, 4);
		await typePrefix(page, editor, 4, 'x');
		await jump(project, 12);
		const expectSameEditor = await rememberEditor(editor);
		const paragraphText = 'Chapter 12, paragraph 45.';
		const paragraph = editor.getByText(paragraphText, { exact: true });
		await editor.focus();
		await paragraph.evaluate((node) =>
			node.scrollIntoView({ block: 'center', behavior: 'instant' }),
		);
		await expect(paragraph).toBeInViewport();
		const paragraphStart = await placeCaretAtParagraphStart(editor, paragraph);
		const caret = paragraphStart + 1;
		await selectTextRange(editor, caret, caret);
		const before = await readViewport(editor);
		expect(before).toMatchObject({
			paragraph: paragraphText,
			prefix: 'C',
			collapsed: true,
			focused: true,
		});
		expect(before.scrollTop).toBeGreaterThan(0);
		expect(argsFor(calls, commands.save)).toHaveLength(0);
		expect(argsFor(calls, 'local_project_save')).toHaveLength(0);

		await page.keyboard.press('ControlOrMeta+z');
		await expect(project.redo).toBeEnabled();
		await expectMarker(project.revision(root), 'Current');
		await expect(project.chapter(12)).toHaveAttribute('aria-current', 'true');
		await expectSameEditor();
		await expectUnchangedViewport(editor, before);

		await page.keyboard.press('ControlOrMeta+Shift+z');
		await expectMarker(project.revision(firstEdit), 'Current');
		await expect(project.chapter(12)).toHaveAttribute('aria-current', 'true');
		await expectSameEditor();
		await expectUnchangedViewport(editor, before);

		const readIds = new Set(chapterReads(calls));
		expect(readIds).toEqual(new Set([chapters[0].id, chapters[3].id, chapters[11].id]));
		expect(argsFor(calls, commands.record)).toEqual([
			{
				baseCommit: root,
				chapters,
				edits: [{ id: chapters[3].id, document: fixtureDocument(4, 'x') }],
				retiredChapterIds: [],
			},
		]);
		const moves = argsFor(calls, commands.move);
		expect(moves).toEqual([
			{
				baseCommit: firstEdit,
				direction: { kind: 'undo' },
				loaded: expect.arrayContaining([chapters[11].id]),
			},
			{
				baseCommit: root,
				direction: { kind: 'redo' },
				loaded: expect.arrayContaining([chapters[11].id]),
			},
		]);
		for (const move of moves) {
			const loaded = (move?.loaded ?? []) as string[];
			for (const id of loaded) {
				expect(readIds.has(id)).toBe(true);
			}
		}
		await jump(project, 4, 'x' + openingText(4));
		await page.keyboard.press('ControlOrMeta+z');
		await expect(editor.getByText(openingText(4), { exact: true })).toBeVisible();
		expect(new Set(chapterReads(calls))).toEqual(readIds);
		expect(argsFor(calls, commands.save)).toHaveLength(0);
		expect(argsFor(calls, 'local_project_save')).toHaveLength(0);
	});

	test('Undo does not fall back to editor history while native Save is held', async ({ page }) => {
		const held = Promise.withResolvers<void>();
		const calls = await mockProjectHistory(page, { holdSave: held.promise });
		await page.goto('/');
		const project = await openProject(page);
		const { editor, workspace } = project;
		await typePrefix(page, editor, 1, 'x');

		try {
			await page.keyboard.press('ControlOrMeta+s');
			await expect
				.poll(() => argsFor(calls, commands.save))
				.toEqual([{ attempt: expect.any(String), baseCommit: root, currentCommit: firstEdit }]);
			await expect(workspace.getByText('Saving…', { exact: true })).toBeVisible();
			await expect(project.undo).toBeDisabled();
			await page.keyboard.press('ControlOrMeta+z');
			await expect(editor.getByText('x' + openingText(1), { exact: true })).toBeVisible();
			expect(argsFor(calls, commands.move)).toEqual([]);
		} finally {
			held.resolve();
		}

		await expect(editor.getByText(openingText(1), { exact: true })).toBeVisible();
		await expect(project.undo).toBeEnabled();
		expect(argsFor(calls, commands.move)).toHaveLength(1);
		await project.history.click();
		await expectMarker(project.revision(firstEdit), 'Saved');
		await expectMarker(project.revision(root), 'Current');
	});

	test('Check Save confirms the pinned revision after a lost reply and leaves later typing separately undoable', async ({
		page,
	}) => {
		const held = Promise.withResolvers<void>();
		const calls = await mockProjectHistory(page, { holdSave: held.promise, loseSaveReply: true });
		await page.goto('/');
		const project = await openProject(page);
		const { editor, workspace } = project;
		const opening = openingText(1);
		const check = workspace.getByRole('button', { name: 'Check Save', exact: true });
		await project.history.click();
		await expectMarker(project.revision(root), 'Saved');
		await typePrefix(page, editor, 1, 'x');

		try {
			await page.keyboard.press('ControlOrMeta+s');
			await expect
				.poll(() => argsFor(calls, commands.save))
				.toEqual([{ attempt: expect.any(String), baseCommit: root, currentCommit: firstEdit }]);
			await expect(workspace.getByText('Saving…', { exact: true })).toBeVisible();
			await expect(editor).toBeFocused();
			await page.keyboard.press('y');
			await expect(editor.getByText('xy' + opening, { exact: true })).toBeVisible();
		} finally {
			held.resolve();
		}

		await expect(
			workspace.getByText('The last save is unconfirmed.', { exact: true }),
		).toBeVisible();
		await expect(workspace.getByRole('alert')).toContainText(
			'Mock Save reply lost after publication.',
		);
		await expectMarker(project.revision(root), 'Saved');
		const [save] = argsFor(calls, commands.save);
		await check.click();
		await expect(check).toHaveCount(0);
		await expectMarker(project.revision(firstEdit), 'Saved');
		expect(argsFor(calls, commands.check)).toEqual([{ attempt: save?.attempt, baseCommit: root }]);
		await expect(workspace.getByText('There are unsaved edits.', { exact: true })).toBeVisible();
		await expect(editor.getByText('xy' + opening, { exact: true })).toBeVisible();

		await project.undo.click();
		await expect(editor.getByText('x' + opening, { exact: true })).toBeVisible();
		await expectMarker(project.revision(firstEdit), 'Current');
		await expect(workspace.getByText('There are no unsaved edits.', { exact: true })).toBeVisible();
		expect(argsFor(calls, commands.record)).toEqual([
			{
				baseCommit: root,
				chapters,
				edits: [{ id: chapters[0].id, document: fixtureDocument(1, 'x') }],
				retiredChapterIds: [],
			},
			{
				baseCommit: firstEdit,
				chapters,
				edits: [{ id: chapters[0].id, document: fixtureDocument(1, 'xy') }],
				retiredChapterIds: [],
			},
		]);
		await project.redo.click();
		await expect(editor.getByText('xy' + opening, { exact: true })).toBeVisible();
		await expectMarker(project.revision(firstEdit), 'Saved');
		await expect(workspace.getByText('There are unsaved edits.', { exact: true })).toBeVisible();
		expect(argsFor(calls, commands.save)).toEqual([save]);
		expect(argsFor(calls, 'local_project_save')).toEqual([]);
	});

	test('visiting a retained alternate and saving selects that exact revision for reopen', async ({
		page,
	}) => {
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const project = await openProject(page);
		const { editor } = project;
		await project.history.click();

		await typePrefix(page, editor, 1, 'x');
		await project.undo.click();
		await expect(editor.getByText(openingText(1), { exact: true })).toBeVisible();
		await typePrefix(page, editor, 1, 'y');
		await project.undo.click();
		await expect(editor.getByText(openingText(1), { exact: true })).toBeVisible();
		await expect(project.revision(alternate)).toBeVisible();

		await project.revision(firstEdit).click();
		await expect(editor.getByText('x' + openingText(1), { exact: true })).toBeVisible();
		await expectMarker(project.revision(firstEdit), 'Current');
		await expectMarker(project.revision(root), 'Saved');
		await chooseFile(page, 'Save Project');
		await expectMarker(project.revision(firstEdit), 'Saved');
		expect(argsFor(calls, commands.save)).toEqual([
			{ attempt: expect.any(String), baseCommit: root, currentCommit: firstEdit },
		]);
		expect(argsFor(calls, commands.record)).toHaveLength(2);
		expect(argsFor(calls, 'local_project_save')).toEqual([]);

		await project.revision(alternate).click();
		await expectMarker(project.revision(alternate), 'Current');
		await expect(editor.getByText('y' + openingText(1), { exact: true })).toBeVisible();
		await expectMarker(project.revision(firstEdit), 'Saved');
		await chooseFile(page, 'Close Project');
		const discard = project.workspace.getByRole('button', { name: 'Discard Unsaved Edits' });
		// A visited revision may make Close ask to discard the unsaved current selection.
		const closed = project.workspace.getByRole('button', { name: 'Open Project', exact: true });
		await expect(discard.or(closed)).toBeVisible();
		if (await discard.isVisible()) {
			await discard.click();
		}
		await expect(editor).toHaveCount(0);
		await openProject(page);
		await expect(editor.getByText('x' + openingText(1), { exact: true })).toBeVisible();
		if (!(await project.revision(firstEdit).isVisible())) {
			await project.history.click();
		}
		await expectMarker(project.revision(firstEdit), 'Current');
		await expectMarker(project.revision(firstEdit), 'Saved');
		await project.revision(alternate).click();
		await expect(editor.getByText('y' + openingText(1), { exact: true })).toBeVisible();
		await expectMarker(project.revision(firstEdit), 'Saved');
		expect(argsFor(calls, 'local_project_open')).toHaveLength(2);
		expect(argsFor(calls, commands.save)).toHaveLength(1);
	});

	for (const failure of ['record', 'move'] as const) {
		test(`a failed history ${failure} preserves the draft and blocks further history writes`, async ({
			page,
		}) => {
			const calls = await mockProjectHistory(page, { fail: failure });
			await page.goto('/');
			const { editor, undo, redo, workspace } = await openProject(page);
			await typePrefix(page, editor, 1, 'x');
			const expectSameEditor = await rememberEditor(editor);
			const before = await readViewport(editor);
			await page.keyboard.press('ControlOrMeta+z');
			await expect(
				workspace.getByRole('alert').filter({ hasText: `Mock history ${failure} refused.` }),
			).toBeVisible();
			await expect(editor.getByText('x' + openingText(1), { exact: true })).toBeVisible();
			await expectSameEditor();
			const after = await readViewport(editor);
			expect(after).toMatchObject({
				paragraph: before.paragraph,
				prefix: before.prefix,
				collapsed: true,
			});
			const attempted = historyWrites(calls).map(({ command }) => command);
			expect(attempted).toEqual(
				failure === 'record' ? [commands.record] : [commands.record, commands.move],
			);
			await expect(undo).toBeDisabled();
			await expect(redo).toBeDisabled();
			await expect(await openFile(page, 'Save Project')).toBeDisabled();
			await page.keyboard.press('Escape');
			await editor.focus();
			await page.keyboard.press('ControlOrMeta+z');
			await page.keyboard.press('ControlOrMeta+Shift+z');
			await page.keyboard.press('ControlOrMeta+s');
			await expect(editor.getByText('x' + openingText(1), { exact: true })).toBeVisible();
			expect(historyWrites(calls).map(({ command }) => command)).toEqual(attempted);
		});
	}
});
