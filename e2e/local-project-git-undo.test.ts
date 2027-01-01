import { expect, test, type Locator, type Page } from '@playwright/test';
import { chooseFile, openFile, type Call } from './fixtures/local-project';
import { captureFixture } from './fixtures/content-capture';
import {
	closeWorkspaceSettings,
	openWorkspaceSettings,
	workspaceSettings,
} from './fixtures/settings';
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
	useOffscreenPageRendering,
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
		history: page.locator('summary').filter({ hasText: /^Revision History$/ }),
		revision: (commit: string) =>
			page.getByRole('button', { name: new RegExp(`^Visit revision ${commit.slice(0, 6)}`, 'i') }),
	};
}

type ProjectUI = ReturnType<typeof ui>;

async function openProject(page: Page) {
	const offscreen = process.env.PAGED_GIT_RETENTION_CONTAINMENT === 'offscreen';
	if (offscreen) {
		await useOffscreenPageRendering(page);
	}
	await chooseFile(page, 'Open Project…');
	const project = ui(page);
	await expect(project.workspace.getByRole('heading', { name: projectTitle })).toBeVisible();
	await expect(project.editor).toBeEditable();
	if (offscreen) {
		await expect(project.editor.locator('.prosemirror-page').first()).toHaveCSS(
			'content-visibility',
			'auto',
		);
	}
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

async function toggleBundledPlugin(page: Page, name: string, enabled: boolean): Promise<void> {
	const manager = await openWorkspaceSettings(page, 'Plugins');
	await manager
		.getByRole('button', { name: `${enabled ? 'Enable' : 'Disable'} ${name}`, exact: true })
		.click();
	const review = manager.getByRole('group', { name: 'Review plugin change', exact: true });
	await review.getByRole('button', { name: 'Confirm change', exact: true }).click();
	const entry = manager.getByRole('article', { name, exact: true });
	await expect(entry.getByRole('status')).toHaveText(enabled ? 'Active' : 'Inactive');
	await closeWorkspaceSettings(page);
	await expect(manager).not.toBeVisible();
}

function argsFor(calls: Call[], command: string) {
	const matching = calls.filter((call) => call.command === command);
	return matching.map(({ args }) => args);
}

function recordedChanges(calls: Call[]) {
	return argsFor(calls, commands.record).map(({ caret: _caret, ...args } = {}) => args);
}

function chapterReads(calls: Call[]) {
	return argsFor(calls, commands.chapter).map((args) => args?.id);
}

function historyWrites(calls: Call[]) {
	return calls.filter(({ command }) =>
		[commands.record, commands.move, commands.save, 'local_project_save'].includes(command),
	);
}

async function expectMarker(button: Locator, marker: 'Current' | 'Published') {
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
	kind: 'copy' | 'cut' | 'paste',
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

// Synthetic events do not edit contenteditable by themselves. Model the DOM update
// between beforeinput and input, as in word-processing-git-history.test.ts.
async function simulateCompositionInput(
	editor: Locator,
	baseline: string,
	value: string,
	phase: 'update' | 'cancel' | 'confirm',
) {
	await editor.evaluate(
		(element, { baseline, value, phase }) => {
			const inputTypes = {
				update: 'insertCompositionText',
				cancel: 'deleteCompositionText',
				confirm: 'insertFromComposition',
			};
			const inputType = inputTypes[phase];
			const init = { bubbles: true, inputType, data: value, isComposing: phase === 'update' };
			const before = new InputEvent('beforeinput', { ...init, cancelable: true });
			// Chromium's constructor does not expose all WebKit composition input types.
			if (before.inputType !== inputType) {
				Object.defineProperty(before, 'inputType', { value: inputType });
			}
			if (!element.dispatchEvent(before)) {
				throw new Error('The editor blocked the simulated composition input.');
			}
			const node = element.querySelector('p')?.firstChild;
			if (!(node instanceof Text)) {
				throw new Error('Expected a text node in the opening paragraph.');
			}
			node.data = value + baseline;
			window.getSelection()!.collapse(node, value.length);
			element.dispatchEvent(new InputEvent('input', init));
		},
		{ baseline, value, phase },
	);
}

async function moveOutlineToRightDock(page: Page) {
	const left = page.locator('[data-dock="INLINE_START"]');
	const right = page.locator('[data-dock="INLINE_END"]');
	const grip = left.getByRole('button', { name: 'Drag Project Outline', exact: true });
	await expect(grip).toBeVisible();
	const source = await grip.boundingBox();
	if (!source) {
		throw new Error('Expected the Project Outline grip.');
	}
	const x = source.x + source.width / 2;
	const y = source.y + source.height / 2;
	await page.mouse.move(x, y);
	await page.mouse.down();
	await page.mouse.move(x + 8, y + 8, { steps: 4 });
	const gap = right.locator('.dock-gap').first();
	await expect(gap).toBeVisible();
	const target = await gap.boundingBox();
	if (!target) {
		throw new Error('Expected the right dock gap.');
	}
	await page.mouse.move(target.x + target.width / 2, target.y + target.height / 2, { steps: 20 });
	await page.mouse.up();
	await expect(page.locator('[data-dock-dragging="true"]')).toHaveCount(0);
	await expect(right.getByRole('navigation', { name: 'Project outline' })).toBeVisible();
	// The drag sensor suppresses document clicks for 50 ms after release.
	await page.waitForTimeout(60);
}

test.describe('Editor content capture', () => {
	test('capture freezes unsubmitted text without flushing the typing group', async ({ page }) => {
		const pin = Promise.withResolvers<void>();
		const probe = await captureFixture(page, pin.promise);
		const calls = await mockProjectHistory(page);
		const now = new Date('2026-01-01T00:00:00Z');
		await page.clock.install({ time: now });
		await page.goto('/');
		const { editor } = await openProject(page);
		const opening = editor.locator('p').first();
		await opening.click();
		await placeCaretAtParagraphStart(editor, opening);
		await page.clock.pauseAt(new Date(now.getTime() + 60_000));
		await page.keyboard.press('b');
		const pending = await probe.begin();
		try {
			await expect.poll(() => probe.pins).toHaveLength(1);
			await page.keyboard.press('c');
			await expect.poll(probe.status).toEqual({ sequence: 2, submitted: 0, serialized: 0 });
		} finally {
			pin.resolve();
		}
		expect(await probe.finish(pending)).toMatchObject({
			commit: root,
			sequence: 1,
			edits: [{ id: chapters[0].id, document: fixtureDocument(1, 'b') }],
		});
		expect(await probe.capture('recorded')).toEqual({ commit: root, generation: 0 });
		expect(await probe.capture()).toMatchObject({
			commit: root,
			sequence: 2,
			edits: [{ id: chapters[0].id, document: fixtureDocument(1, 'bc') }],
		});
		expect(historyWrites(calls)).toEqual([]);
		await page.clock.runFor(400);
		await expect.poll(() => recordedChanges(calls)).toHaveLength(1);
	});

	test('a later queued recording survives confirmation of the first edit', async ({ page }) => {
		const reply = Promise.withResolvers<void>();
		const probe = await captureFixture(page);
		const calls = await mockProjectHistory(page, { holdRecordingReply: reply.promise });
		await page.goto('/');
		const { editor } = await openProject(page);
		await typePrefix(page, editor, 1, 'b');
		await expect.poll(() => recordedChanges(calls)).toHaveLength(1);
		const live = await probe.begin();
		const recorded = await probe.begin('recorded');
		try {
			await page.keyboard.press('c');
			await expect.poll(probe.status).toEqual({ sequence: 2, submitted: 2, serialized: 0 });
			expect(probe.pins).toEqual([]);
			expect(recordedChanges(calls)).toHaveLength(1);
		} finally {
			reply.resolve();
		}
		expect(await probe.finish(live)).toMatchObject({
			commit: firstEdit,
			generation: 1,
			sequence: 2,
			edits: [{ id: chapters[0].id, document: fixtureDocument(1, 'bc') }],
			retired: [],
		});
		expect(await probe.finish(recorded)).toEqual({ commit: firstEdit, generation: 1 });
		expect(await probe.capture()).toMatchObject({ commit: alternate, generation: 2, edits: [] });
		expect(historyWrites(calls).map(({ command }) => command)).toEqual([
			commands.record,
			commands.record,
		]);
		expect(await probe.status()).toMatchObject({ serialized: 1 });
	});

	test('a verified range replacement publishes one edit and navigation changes the generation', async ({
		page,
	}) => {
		const probe = await captureFixture(page);
		const { calls, project } = await openRangeProject(page);
		await page.setViewportSize({ width: 1230, height: 860 });
		await selectChapterRange(project.editor);
		expect(await probe.status()).toEqual({ sequence: 0, submitted: 0, serialized: 0 });
		await page.keyboard.press('x');
		await expectMarker(project.revision(firstEdit), 'Current');
		expect(await probe.capture()).toMatchObject({
			commit: firstEdit,
			sequence: 1,
			generation: 1,
			edits: [],
		});
		expect(recordedChanges(calls)[0]).toMatchObject({
			chapters: mergedOutline,
			retiredChapterIds: retired,
		});
		await project.undo.click();
		expect(await probe.capture()).toMatchObject({ commit: root, generation: 2, sequence: 2 });
		await project.redo.click();
		expect(await probe.capture()).toMatchObject({ commit: firstEdit, generation: 3, sequence: 3 });
		await project.revision(root).click();
		expect(await probe.capture()).toMatchObject({ commit: root, generation: 4, sequence: 4 });
		expect(recordedChanges(calls)).toHaveLength(1);
	});

	test('an outstanding pin yields to recording and a closed opening cannot be reused', async ({
		page,
	}) => {
		const pin = Promise.withResolvers<void>();
		const probe = await captureFixture(page, pin.promise);
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const { editor } = await openProject(page);
		const pending = await probe.begin();
		await expect.poll(() => probe.pins).toHaveLength(1);
		await typePrefix(page, editor, 1, 'b');
		await expect.poll(() => recordedChanges(calls)).toHaveLength(1);
		expect(await probe.finish(pending)).toBe('Capture interrupted');
		const closing = await probe.begin();
		await expect.poll(() => probe.pins).toHaveLength(2);
		const queued = await probe.begin('recorded');
		await chooseFile(page, 'Close Project');
		await expect(editor).toHaveCount(0);
		pin.resolve();
		expect(await probe.finish(closing)).toBe('Capture interrupted');
		expect(await probe.finish(queued)).toBe('Capture interrupted');
		expect(probe.pins).toHaveLength(2);
		expect(await probe.capture()).toBe('Capture unavailable');
		await openProject(page);
		expect(await probe.capture()).toMatchObject({
			commit: firstEdit,
			generation: 0,
			sequence: 0,
			edits: [],
		});
		expect(recordedChanges(calls)).toHaveLength(1);
	});

	test('a pending merge transfers the complete outline and only the surviving edit', async ({
		page,
	}) => {
		const reply = Promise.withResolvers<void>();
		const probe = await captureFixture(page);
		const calls = await mockProjectHistory(page, {
			documents: rangeDocuments,
			holdRecordingReply: reply.promise,
		});
		await page.goto('/');
		const project = await openProject(page);
		await loadRangeChapters(project);
		await jump(project, 1);
		await typePrefix(page, project.editor, 1, 'z');
		await expect.poll(() => recordedChanges(calls)).toHaveLength(1);
		const pending = await probe.begin();
		try {
			await selectChapterRange(project.editor);
			await page.keyboard.press('x');
			await expectOutline(project, mergedOutline);
			expect(await probe.status()).toEqual({ sequence: 2, submitted: 2, serialized: 0 });
		} finally {
			reply.resolve();
		}
		const capture = await probe.finish(pending);
		await expect.poll(() => recordedChanges(calls)).toHaveLength(2);
		expect(capture).toEqual({
			commit: firstEdit,
			generation: 1,
			sequence: 2,
			outline: mergedOutline,
			retired,
			edits: recordedChanges(calls)[1].edits,
		});
		expect(await probe.status()).toMatchObject({ serialized: 1 });
	});

	test('both captures follow sibling visits and returning to the same revision', async ({
		page,
	}) => {
		const probe = await captureFixture(page);
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const project = await openProject(page);
		await project.history.click();
		await typePrefix(page, project.editor, 1, 'x');
		await expectMarker(project.revision(firstEdit), 'Current');
		await project.undo.click();
		await expectMarker(project.revision(root), 'Current');
		await typePrefix(page, project.editor, 1, 'y');
		await expectMarker(project.revision(alternate), 'Current');

		let generation = 3;
		for (const [commit, prefix] of [
			[firstEdit, 'x'],
			[alternate, 'y'],
			[root, ''],
			[firstEdit, 'x'],
		]) {
			await project.revision(commit).click();
			await expectMarker(project.revision(commit), 'Current');
			await expect(
				project.editor.getByText(prefix + openingText(1), { exact: true }),
			).toBeVisible();
			generation++;
			expect(await probe.capture()).toMatchObject({
				commit,
				generation,
				sequence: generation,
				edits: [],
			});
			expect(await probe.capture('recorded')).toEqual({ commit, generation });
		}
		await expectMarker(project.revision(root), 'Published');
		const parents = recordedChanges(calls).map((record) => record.baseCommit);
		expect(parents).toEqual([root, root]);
		expect(argsFor(calls, commands.save)).toEqual([]);
	});

	for (const outcome of ['refused', 'reply lost']) {
		test(`both captures survive a file update with the write ${outcome}`, async ({ page }) => {
			const probe = await captureFixture(page);
			const calls = await mockProjectHistory(page, {
				refuseFileUpdates: outcome === 'refused',
				loseSaveReply: outcome === 'reply lost',
			});
			const now = new Date('2026-01-01T00:00:00Z');
			await page.clock.install({ time: now });
			await page.goto('/');
			const { editor, workspace } = await openProject(page);
			await typePrefix(page, editor, 1, 'x');
			await expect.poll(() => recordedChanges(calls)).toHaveLength(1);
			const position = { commit: firstEdit, generation: 1 };
			expect(await probe.capture('recorded')).toEqual(position);
			await page.keyboard.press('ControlOrMeta+s');
			await expect(workspace.getByRole('alert')).toContainText(
				'Could not confirm the project file update',
			);
			expect(await probe.capture()).toMatchObject({ ...position, sequence: 1, edits: [] });
			expect(await probe.capture('recorded')).toEqual(position);
			await page.clock.pauseAt(new Date(now.getTime() + 60_000));
			await page.keyboard.press('y');
			expect(await probe.capture()).toMatchObject({
				...position,
				sequence: 2,
				edits: [{ id: chapters[0].id, document: fixtureDocument(1, 'xy') }],
			});
			expect(await probe.capture('recorded')).toEqual(position);
			expect(recordedChanges(calls)).toHaveLength(1);
			expect(argsFor(calls, commands.save)).toHaveLength(1);
			expect(argsFor(calls, commands.check)).toEqual([]);
		});
	}

	test('failed recording suppresses both modes without retrying a write', async ({ page }) => {
		const probe = await captureFixture(page);
		const calls = await mockProjectHistory(page, { fail: 'record' });
		await page.goto('/');
		const { editor } = await openProject(page);
		await typePrefix(page, editor, 1, 'b');
		await expect.poll(() => recordedChanges(calls)).toHaveLength(1);
		expect(await probe.capture()).toBe('Capture unavailable');
		expect(await probe.capture('recorded')).toBe('Capture unavailable');
		expect(probe.pins).toEqual([]);
		expect(recordedChanges(calls)).toHaveLength(1);
	});
});

test.describe('Git-backed project Undo', () => {
	for (const { name, left, right, beforeEnter = '', afterEnter = '' } of [
		{
			name: 'Enter followed by typing',
			left: 'The boats',
			right: ' left at dawn.',
			afterEnter: 'All',
		},
		{ name: 'Enter alone after a pause', left: 'The boats left at dawn.', right: '' },
		{
			name: 'Typing followed by Enter',
			left: 'The boats',
			right: '',
			beforeEnter: ' left at dawn.',
		},
		{
			name: 'Typing on both sides of Enter',
			left: 'The boats',
			right: ' at dawn.',
			beforeEnter: ' left',
			afterEnter: 'They arrived',
		},
	]) {
		test(`${name} records one revision and Undo removes the break`, async ({ page }) => {
			const id = chapters[0].id;
			const opening = paragraph(text('Opening paragraph.'));
			const ending = paragraph(text('The harbor was quiet.'));
			const originalText = left + right;
			const original = authoredDocument(opening, paragraph(text(originalText)), ending);
			const calls = await mockProjectHistory(page, { documents: new Map([[id, original]]) });
			await page.goto('/');
			const { editor } = await openProject(page);
			const target = editor.getByText(originalText, { exact: true });
			const start = await placeCaretAtParagraphStart(editor, target);
			await selectTextRange(editor, start + left.length, start + left.length);
			if (beforeEnter) {
				await page.keyboard.insertText(beforeEnter);
			}
			await page.keyboard.press('Enter');
			if (afterEnter) {
				await page.keyboard.insertText(afterEnter);
			}
			const next = afterEnter + right;
			const expected = authoredDocument(
				opening,
				paragraph(text(left + beforeEnter)),
				next ? paragraph(text(next)) : paragraph(),
				ending,
			);
			await expect
				.poll(() => argsFor(calls, commands.record).map((args) => args?.edits))
				.toEqual([[{ id, document: expected }]]);
			await page.keyboard.press('ControlOrMeta+z');
			await expect(target).toBeInViewport();
			await expect(editor.locator('.prosemirror-page').first().locator('p')).toHaveText([
				'Opening paragraph.',
				originalText,
				'The harbor was quiet.',
			]);
			if (process.env.WIDE_PROJECT_BOUNDED_PAGE_TRIAL === '1') {
				await expect
					.poll(() => readViewport(editor))
					.toMatchObject({
						paragraph: originalText,
						prefix: left,
						collapsed: true,
						focused: true,
					});
			}
		});
	}

	test('moves the caret and types after Enter at an automatic page split', async ({ page }) => {
		const prose = 'Early boats travel past the harbor wall. '.repeat(100).trim();
		const chapter = chapters[0].id;
		const original = authoredDocument(paragraph(text(prose)), pageBreak, tail);
		const calls = await mockProjectHistory(page, { documents: new Map([[chapter, original]]) });
		await page.goto('/');
		const { editor } = await openProject(page);
		const continuation = editor.locator('p[data-peer="true"]').first();
		await expect(continuation).toBeAttached();
		await continuation.evaluate((paragraph) => {
			// An offscreen page can have a box before the browser renders its paragraphs.
			paragraph.closest('.prosemirror-page')?.scrollIntoView({ block: 'start' });
		});
		await expect(continuation).toBeInViewport();
		const offset = await placeCaretAtParagraphStart(editor, continuation);
		const insideContinuation = offset + 2;
		await selectTextRange(editor, insideContinuation, insideContinuation);
		const caretAt = (position: number) => ({ anchor: position, focus: position, collapsed: true });
		await page.keyboard.press('ArrowRight');
		await expect.poll(() => selectionOffsets(editor)).toEqual(caretAt(insideContinuation + 1));
		await page.keyboard.press('ArrowLeft');
		await expect.poll(() => selectionOffsets(editor)).toEqual(caretAt(insideContinuation));
		await placeCaretAtParagraphStart(editor, continuation);
		await page.keyboard.press('Enter');
		await page.keyboard.insertText('New text: ');
		const expected = authoredDocument(
			paragraph(text(prose.slice(0, offset))),
			paragraph(text(`New text: ${prose.slice(offset)}`)),
			pageBreak,
			tail,
		);
		await expect
			.poll(() => argsFor(calls, commands.record).map((args) => args?.edits))
			.toEqual([[{ id: chapter, document: expected }]]);
		await expect
			.poll(() => selectionOffsets(editor))
			.toEqual(caretAt(offset + 'New text: '.length));
		await expect(editor.locator('.prosemirror-page-end')).toHaveCount(1);
		await page.keyboard.press('ControlOrMeta+z');
		await expect.poll(() => argsFor(calls, commands.move)).toHaveLength(1);
		await expect(editor.getByText('New text:', { exact: false })).toHaveCount(0);
		if (process.env.WIDE_PROJECT_BOUNDED_PAGE_TRIAL === '1') {
			await expect.poll(() => selectionOffsets(editor)).toEqual(caretAt(offset));
		}
	});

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
			expect(recordedChanges(calls)).toEqual([
				{
					baseCommit: root,
					chapters: mergedOutline,
					edits: [
						{ id: survivor, document: authoredDocument(...edit.paragraphs, pageBreak, tail) },
					],
					retiredChapterIds: retired,
				},
			]);
			const writes = historyWrites(calls);
			expect(writes[0]?.command).toBe(commands.record);
			expect(writes.slice(1)).toEqual([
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

	test('large rich-text Cut and Paste across loaded chapters round-trip through Git', async ({
		page,
	}) => {
		test.skip(
			process.env.WIDE_PROJECT_BOUNDED_PAGE_TRIAL === '1',
			'This regression compares all rendered paragraphs; bounded pages have separate clipboard coverage.',
		);
		const middle = [3, 4].map((chapter) =>
			Array.from({ length: 64 }, (_, index) =>
				index === 0
					? openingText(chapter)
					: `Chapter ${chapter}, line ${index + 1}: water and reeds.`,
			),
		);
		const third = middle[0].map((value) => paragraph(text(value, 'bold')));
		const fourth = middle[1].map((value) => paragraph(text(value, 'italic')));
		const documents = new Map(rangeDocuments);
		documents.set(chapters[2].id, authoredDocument(...third));
		documents.set(chapters[3].id, authoredDocument(...fourth));
		const calls = await mockProjectHistory(page, { documents });
		await page.goto('/');
		const project = await openProject(page);
		const { editor } = project;
		await project.history.click();
		await expectMarker(project.revision(root), 'Current');
		await loadRangeChapters(project);
		await expect
			.poll(() => editor.locator('.prosemirror-page').count())
			.toBeGreaterThan(rangeFrontier.length + 1);
		expect(chapterReads(calls)).toEqual(rangeFrontier);

		const middleHtml = [
			...middle[0].map((value) => `P:<strong>${value}</strong>`),
			...middle[1].map((value) => `P:<em>${value}</em>`),
		];
		const retainedBlocks = ['pageEnd', `H2:${tailText}`];
		const originalBlocks = [
			'P:<strong>Keep</strong> left remove.',
			...middleHtml,
			`P:<em>${rightText}</em>`,
			...retainedBlocks,
		];
		async function expectChapterStarts(ids: string[]) {
			const markers = editor.locator('[data-chapter-start]');
			await expect
				.poll(() =>
					markers.evaluateAll((nodes) =>
						nodes.map((node) => node.getAttribute('data-chapter-start')),
					),
				)
				.toEqual(ids);
		}
		async function undoMerge() {
			await jump(project, 2, 'Keep');
			await project.undo.click();
			await expectMarker(project.revision(root), 'Current');
			await expectOutline(project, chapters);
			// Undo remounts the changed chapter. Re-admit the cached preceding chapter
			// before reading the restored chapters, which were not mounted during Undo.
			await jump(project, 1);
			await loadRangeChapters(project);
			await expectChapterStarts(rangeFrontier);
			await expect.poll(() => rangeBlocks(editor)).toEqual(originalBlocks);
		}

		await expectChapterStarts(rangeFrontier);
		await selectChapterRange(editor);
		const cut = await rangeClipboard(editor, 'cut');
		expect(cut.text).toBe(['remove.', ...middle.flat(), 'Right remove; '].join('\n\n'));
		const clipboardBlocks = await editor.evaluate((element, html) => {
			const template = element.ownerDocument.createElement('template');
			template.innerHTML = html;
			return Array.from(
				template.content.children,
				(block) => `${block.tagName}:${block.innerHTML}`,
			);
		}, cut.html);
		expect(clipboardBlocks).toEqual(['P:remove.', ...middleHtml, 'P:<em>Right remove; </em>']);
		const mergedStarts = rangeFrontier.slice(0, 2);
		await expectMarker(project.revision(firstEdit), 'Current');
		await expectOutline(project, mergedOutline);
		await expectChapterStarts(mergedStarts);
		await expect
			.poll(() => rangeBlocks(editor))
			.toEqual(['P:<strong>Keep</strong> left <em>kept.</em>', ...retainedBlocks]);

		await undoMerge();
		// The selection contains only paragraphs, so its HTML can replace the same wide range.
		await selectChapterRange(editor);
		await rangeClipboard(editor, 'paste', cut);
		await expectMarker(project.revision(alternate), 'Current');
		await expectOutline(project, mergedOutline);
		await expectChapterStarts(mergedStarts);
		await expect.poll(() => rangeBlocks(editor)).toEqual(originalBlocks);

		await undoMerge();
		await jump(project, 2, leftText);
		await project.redo.click();
		await expectMarker(project.revision(alternate), 'Current');
		await expectOutline(project, mergedOutline);
		await jump(project, 1);
		await expectChapterStarts(mergedStarts);
		await expect.poll(() => rangeBlocks(editor)).toEqual(originalBlocks);

		const cutBody = paragraph(leftMark, text(' left '), rightMark);
		const pastedBody = [
			paragraph(leftMark, text(' left remove.')),
			...third,
			...fourth,
			paragraph(text(rightText, 'italic')),
		];
		expect(recordedChanges(calls)).toEqual(
			[[cutBody], pastedBody].map((body) => ({
				baseCommit: root,
				chapters: mergedOutline,
				edits: [{ id: survivor, document: authoredDocument(...body, pageBreak, tail) }],
				retiredChapterIds: retired,
			})),
		);
		expect(argsFor(calls, commands.move)).toEqual([
			{ baseCommit: firstEdit, direction: { kind: 'undo' }, loaded: mergedStarts },
			{ baseCommit: alternate, direction: { kind: 'undo' }, loaded: mergedStarts },
			{ baseCommit: root, direction: { kind: 'redo' }, loaded: rangeFrontier },
		]);
		expect(chapterReads(calls)).toEqual([...rangeFrontier, ...retired, ...retired]);
	});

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
	for (const intent of ['none', 'wheel', 'scrollbar'] as const) {
		const name =
			intent === 'none'
				? 'an adjacent outline jump keeps the opening in view while preceding pages reflow'
				: `an adjacent outline jump releases its anchor on ${intent} intent`;
		test(name, async ({ page }) => {
			const prose = 'At sunset the water shone and the boats turned toward the familiar harbor. ';
			const documents = new Map(
				[1, 2].map((chapter) => {
					const paragraphs = Array.from({ length: 191 }, (_, index) =>
						paragraph(text(`${chapter}.${index + 1} ${prose.repeat(5)}`)),
					);
					return [
						chapters[chapter - 1].id,
						authoredDocument(paragraph(text(openingText(chapter))), ...paragraphs),
					];
				}),
			);
			const calls = await mockProjectHistory(page, { documents });
			await page.goto('/');
			const project = await openProject(page);
			await jump(project, 12);
			await jump(project, 1);
			const sameEditor = await rememberEditor(project.editor);
			const viewport = project.editor
				.locator(
					'xpath=ancestor::div[contains(concat(" ", normalize-space(@class), " "), " viewport ")]',
				)
				.first();
			if (intent !== 'none') {
				await viewport.evaluate((node, intent) => {
					// Scroll while the outline anchor is active, before the next layout frame.
					const scroll = new MutationObserver(() => {
						if (node.style.overflowAnchor !== 'none') {
							return;
						}
						scroll.disconnect();
						if (intent === 'wheel') {
							node.dispatchEvent(new WheelEvent('wheel', { deltaY: -100 }));
							node.dataset.wheelReleasedAnchor = String(node.style.overflowAnchor !== 'none');
						}
						// A scrollbar can move the scroll position without delivering input to the editor.
						const before = node.scrollTop;
						node.scrollTop = 0;
						node.dataset.testScrollMoved = String(before > 0 && node.scrollTop === 0);
					});
					scroll.observe(node, { attributeFilter: ['style'] });
				}, intent);
			}
			await project.chapter(2).click();
			await expect(project.chapter(2)).toHaveAttribute('aria-current', 'true');
			const opening = project.editor.getByText(openingText(2), { exact: true });
			if (intent !== 'none') {
				if (intent === 'wheel') {
					await expect(viewport).toHaveAttribute('data-wheel-released-anchor', 'true');
				}
				await expect(viewport).toHaveAttribute('data-test-scroll-moved', 'true');
				await expect.poll(() => viewport.evaluate((node) => node.style.overflowAnchor)).toBe('');
				await expect.poll(() => viewport.evaluate((node) => node.scrollTop)).toBe(0);
				await expect(opening).not.toBeInViewport();
			} else {
				const pageStart = project.editor.locator(`[data-chapter-start="${chapters[1].id}"]`);
				await expect
					.poll(async () => Number(await pageStart.getAttribute('data-index')))
					.toBeGreaterThan(2);
				await expect.poll(() => viewport.evaluate((node) => node.style.overflowAnchor)).toBe('');
				await expect(opening).toBeInViewport();
			}
			await sameEditor();
			expect(chapterReads(calls)).toEqual([chapters[0].id, chapters[11].id, chapters[1].id]);
			expect(historyWrites(calls)).toEqual([]);
		});
	}

	test('rapid scrollbar jumps keep unpaginated text inside the paper stack', async ({ page }) => {
		const prose = 'At sunset the water shone and the boats turned toward the familiar harbor. ';
		const body = Array.from({ length: 192 }, (_, index) =>
			paragraph(text(`${index + 1}. ${prose.repeat(5)}`)),
		);
		await mockProjectHistory(page, {
			documents: new Map([[chapters[0].id, authoredDocument(...body)]]),
		});
		await page.goto('/');
		const { editor } = await openProject(page);
		const viewport = editor
			.locator(
				'xpath=ancestor::div[contains(concat(" ", normalize-space(@class), " "), " viewport ")]',
			)
			.first();
		const overflows = await viewport.evaluate(async (node) => {
			const host = node.firstElementChild!;
			const overflows: number[] = [];
			for (const fraction of [0, 0.9, 0.15, 0.75, 0]) {
				node.scrollTop = fraction * (node.scrollHeight - node.clientHeight);
				const origin = node.getBoundingClientRect().top;
				const paperEnd = host.getBoundingClientRect().bottom - origin + node.scrollTop;
				overflows.push(node.scrollHeight - Math.max(node.clientHeight, paperEnd));
				await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
			}
			return overflows;
		});
		expect(Math.max(...overflows)).toBeLessThanOrEqual(1);
	});

	test('bounded pages keep full chapter content available to Copy, Cut and Git Undo', async ({
		page,
	}) => {
		test.skip(
			process.env.WIDE_PROJECT_BOUNDED_PAGE_TRIAL !== '1',
			'Requires the bounded page flag',
		);
		const prose = 'At sunset the water shone and the boats turned toward the familiar harbor. ';
		const middle = Array.from(
			{ length: 192 },
			(_, index) => `${index + 1}. ${prose.repeat(5).trimEnd()}`,
		);
		const start = 'Selection begins here.';
		const end = 'Retain this ending.';
		const documents = new Map([
			[
				chapters[0].id,
				authoredDocument(
					paragraph(text(openingText(1))),
					paragraph(text(start)),
					...middle.map((value) => paragraph(text(value, 'italic'))),
				),
			],
			[chapters[1].id, authoredDocument(paragraph(text(openingText(2))), paragraph(text(end)))],
		]);
		const calls = await mockProjectHistory(page, { documents });
		await page.goto('/');
		const project = await openProject(page);
		const { editor } = project;
		await jump(project, 2);
		const placeholders = editor.locator('[data-page-placeholder]');
		await expect.poll(() => placeholders.count()).toBeGreaterThan(5);
		await expect(placeholders.first()).toBeEmpty();
		// The outline jump already placed the caret in Chapter 2; leave it there while scrolling.
		await editor.evaluate((node) => {
			const viewport = node.closest<HTMLElement>('.viewport');
			if (!viewport) {
				throw new Error('Expected a manuscript viewport');
			}
			// Signal the same intent as scrolling away from an in-progress outline jump.
			viewport.dispatchEvent(new WheelEvent('wheel', { deltaY: -100 }));
			viewport.scrollTop = 0;
		});
		const first = editor.getByText(start, { exact: true });
		await expect(first).toBeInViewport();
		await editor.evaluate(
			async (root, { start, end }) => {
				const paragraphs = Array.from(root.querySelectorAll('p'));
				const left = paragraphs.find((paragraph) => paragraph.textContent === start)?.firstChild;
				const right = paragraphs.find((paragraph) => paragraph.textContent === end)?.firstChild;
				if (!left || !right) {
					throw new Error('Expected both endpoints to be mounted.');
				}
				await new Promise<void>((resolve) => {
					root.ownerDocument.addEventListener('selectionchange', () => queueMicrotask(resolve), {
						once: true,
					});
					root.ownerDocument.getSelection()?.setBaseAndExtent(right, 0, left, 0);
				});
			},
			{ start, end: openingText(2) },
		);
		await expect.poll(() => placeholders.count()).toBeGreaterThan(5);
		const copied = await rangeClipboard(editor, 'copy');
		const cut = await rangeClipboard(editor, 'cut');
		expect(copied).toEqual(cut);
		expect(cut.text).toBe([start, ...middle, ''].join('\n\n'));
		expect(cut.html).toContain('<em>');
		await expect
			.poll(() => argsFor(calls, commands.record).at(-1)?.edits)
			.toEqual([
				{
					id: chapters[0].id,
					document: authoredDocument(
						paragraph(text(openingText(1))),
						paragraph(text(openingText(2))),
						paragraph(text(end)),
					),
				},
			]);
		await page.keyboard.press('ControlOrMeta+z');
		await expect(project.chapter(2)).toBeAttached();
		await expect(first).toBeInViewport();
		await jump(project, 2);
		await expect(editor.getByText(end, { exact: true })).toBeAttached();
		await expect(page.getByRole('alert')).toHaveCount(0);
	});

	test('bounded outline aligns the last chapter at the top of a tall viewport', async ({
		page,
	}) => {
		test.skip(
			process.env.WIDE_PROJECT_BOUNDED_PAGE_TRIAL !== '1',
			'Requires the bounded page flag',
		);
		await page.setViewportSize({ width: 1280, height: 1800 });
		const prose = 'At sunset the water shone and the boats turned toward the familiar harbor. ';
		const paragraphs = Array.from({ length: 100 }, () =>
			paragraph(text(prose.repeat(5).trimEnd())),
		);
		await mockProjectHistory(page, {
			documents: new Map([
				[chapters[10].id, authoredDocument(paragraph(text(openingText(11))), ...paragraphs)],
				[chapters[11].id, authoredDocument(paragraph(text(openingText(12))))],
			]),
		});
		await page.goto('/');
		const project = await openProject(page);
		await jump(project, 11);
		await jump(project, 12);
		const pageStart = project.editor.locator(`[data-chapter-start="${chapters[11].id}"]`);
		const aligned = () =>
			pageStart.evaluate((node) => {
				const viewport = node.closest('.viewport');
				if (!viewport || !node.closest('.host')) {
					return false;
				}
				const gap = node.getBoundingClientRect().top - viewport.getBoundingClientRect().top;
				const gutter = parseFloat(getComputedStyle(node.closest('.host')!).paddingBlockStart);
				return Math.abs(gap - gutter) <= 2;
			});

		await expect.poll(aligned).toBe(true);
		await jump(project, 11);
		await jump(project, 12);
		await expect.poll(aligned).toBe(true);
	});

	for (const input of ['shortcut', 'button'] as const) {
		test(`bounded history restores multi-paragraph caret bookmarks through queued ${input} Undo`, async ({
			page,
		}) => {
			test.skip(
				process.env.WIDE_PROJECT_BOUNDED_PAGE_TRIAL !== '1',
				'Requires the bounded page flag',
			);
			const id = chapters[0].id;
			const original = 'The boats left at dawn.';
			const split = 'The boats left';
			const last = 'The harbor was quiet. at dawn.';
			const typed = 'The harbor was quiet.';
			const holdMove = Promise.withResolvers<void>();
			const calls = await mockProjectHistory(page, {
				holdMove: holdMove.promise,
				documents: new Map([
					[
						id,
						authoredDocument(
							paragraph(text('Opening paragraph.')),
							paragraph(text(original)),
							paragraph(text('Closing paragraph.')),
						),
					],
				]),
			});
			await page.goto('/');
			const { editor, undo } = await openProject(page);
			const start = await placeCaretAtParagraphStart(
				editor,
				editor.getByText(original, { exact: true }),
			);
			await selectTextRange(editor, start + split.length, start + split.length);
			await page.keyboard.press('Enter');
			await page.keyboard.insertText('Another paragraph.');
			await page.keyboard.press('Enter');
			await page.keyboard.insertText(typed);
			await expect.poll(() => argsFor(calls, commands.record)).toHaveLength(1);
			await page.keyboard.insertText(' A little more.');
			await expect.poll(() => argsFor(calls, commands.record)).toHaveLength(2);

			async function requestUndo(): Promise<void> {
				if (input === 'button') {
					await expect(undo).toBeEnabled();
					await undo.click();
				} else {
					await page.keyboard.press('ControlOrMeta+z');
				}
			}
			try {
				await requestUndo();
				await expect.poll(() => argsFor(calls, commands.move)).toHaveLength(1);
				await requestUndo();
				expect(argsFor(calls, commands.move)).toHaveLength(1);
			} finally {
				holdMove.resolve();
			}
			await expect
				.poll(() => argsFor(calls, commands.move).map((args) => args?.baseCommit))
				.toEqual([alternate, firstEdit]);
			await expect(editor.getByText(original, { exact: true })).toBeVisible();
			await expect
				.poll(() => readViewport(editor))
				.toMatchObject({ paragraph: original, prefix: split, focused: true, collapsed: true });

			await page.keyboard.press('ControlOrMeta+Shift+z');
			await expect(editor.getByText(last, { exact: true })).toBeVisible();
			await expect
				.poll(() => readViewport(editor))
				.toMatchObject({ paragraph: last, prefix: typed, focused: true, collapsed: true });
		});
	}

	test('bounded Undo without commit metadata stays at the surviving edit boundary', async ({
		page,
	}) => {
		test.skip(
			process.env.WIDE_PROJECT_BOUNDED_PAGE_TRIAL !== '1',
			'Requires the bounded page flag',
		);
		const id = chapters[0].id;
		const edited = 'Edited paragraph.';

		const calls = await mockProjectHistory(page, {
			omitCaretMetadata: true,
			documents: new Map([
				[
					id,
					authoredDocument(
						paragraph(text('Opening paragraph.')),
						paragraph(text(edited)),
						paragraph(text('Closing paragraph.')),
					),
				],
			]),
		});
		await page.goto('/');
		const project = await openProject(page);
		const { editor } = project;
		const start = await placeCaretAtParagraphStart(
			editor,
			editor.getByText(edited, { exact: true }),
		);
		await selectTextRange(editor, start + edited.length, start + edited.length);
		await page.keyboard.press('Enter');
		await page.keyboard.insertText('First added paragraph.');
		await page.keyboard.press('Enter');
		const last = 'Second added paragraph.';
		await page.keyboard.insertText(last);
		await page.keyboard.press('ControlOrMeta+s');
		await expect.poll(() => argsFor(calls, commands.save)).toHaveLength(1);
		await expect(project.undo).toBeEnabled();
		await page.reload();
		await openProject(page);
		await editor.focus();
		const lastStart = await placeCaretAtParagraphStart(
			editor,
			editor.getByText(last, { exact: true }),
		);
		await selectTextRange(editor, lastStart + last.length - 1, lastStart + last.length - 1);
		await expect.poll(() => readViewport(editor)).toMatchObject({ paragraph: last, focused: true });
		await page.keyboard.press('ControlOrMeta+z');
		await expect(editor.getByText(last, { exact: true })).toHaveCount(0);
		await expect
			.poll(() => readViewport(editor))
			.toMatchObject({ paragraph: edited, prefix: edited, collapsed: true, focused: true });
	});

	test('Undo and Redo restore commit caret positions after reopening', async ({ page }) => {
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const { editor, undo } = await openProject(page);
		const original = 'Chapter 1, paragraph 2.';
		const start = await placeCaretAtParagraphStart(
			editor,
			editor.getByText(original, { exact: true }),
		);
		await selectTextRange(editor, start + original.length, start + original.length);
		await page.keyboard.press('Enter');
		await page.keyboard.insertText('First added paragraph.');
		await page.keyboard.press('Enter');
		const last = 'Second added paragraph.';
		await page.keyboard.insertText(last);
		await expect.poll(() => argsFor(calls, commands.record)).toHaveLength(1);
		expect(argsFor(calls, commands.record)[0]?.caret).toMatchObject({
			before: { chapter: chapters[0].id, block: 1, offset: original.length },
			after: { chapter: chapters[0].id, block: 3, offset: last.length },
		});
		await page.reload();
		await openProject(page);
		await expect(editor.getByText(last, { exact: true })).toBeVisible();
		const lastStart = await placeCaretAtParagraphStart(
			editor,
			editor.getByText(last, { exact: true }),
		);
		await selectTextRange(editor, lastStart + last.length, lastStart + last.length);
		await undo.click();
		await expect(editor.getByText(last, { exact: true })).toHaveCount(0);
		await expect
			.poll(() => readViewport(editor))
			.toMatchObject({ paragraph: original, prefix: original, collapsed: true });
		await page.keyboard.press('ControlOrMeta+Shift+z');
		await expect(editor.getByText(last, { exact: true })).toBeVisible();
		await expect
			.poll(() => readViewport(editor))
			.toMatchObject({ paragraph: last, prefix: last, collapsed: true });
		expect(argsFor(calls, commands.save)).toHaveLength(0);
	});

	test('bounded Git Undo and Redo keep the caret in the edited paragraph', async ({ page }) => {
		test.skip(
			process.env.WIDE_PROJECT_BOUNDED_PAGE_TRIAL !== '1',
			'Requires the bounded page flag',
		);
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const { editor } = await openProject(page);
		const value = 'Chapter 1, paragraph 12.';
		const target = editor.getByText(value, { exact: true });
		const start = await placeCaretAtParagraphStart(editor, target);
		await selectTextRange(editor, start + 10, start + 10);
		await page.keyboard.press('x');
		await expect.poll(() => argsFor(calls, commands.record)).toHaveLength(1);
		const caret = (offset: number) => ({ anchor: offset, focus: offset, collapsed: true });
		await page.keyboard.press('ControlOrMeta+z');
		await expect(target).toBeInViewport();
		await expect.poll(() => selectionOffsets(editor)).toEqual(caret(start + 10));
		await page.keyboard.press('ControlOrMeta+Shift+z');
		await expect(
			editor.getByText(`${value.slice(0, 10)}x${value.slice(10)}`, { exact: true }),
		).toBeInViewport();
		await expect.poll(() => selectionOffsets(editor)).toEqual(caret(start + 11));
	});

	test('bounded Git Undo restores matching endpoints and collapses an unmatched range', async ({
		page,
	}) => {
		test.skip(
			process.env.WIDE_PROJECT_BOUNDED_PAGE_TRIAL !== '1',
			'Requires the bounded page flag',
		);
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const { editor, redo } = await openProject(page);
		await typePrefix(page, editor, 1, 'x');
		await expect.poll(() => argsFor(calls, commands.record)).toHaveLength(1);
		const untouched = 'Chapter 1, paragraph 2.';
		const offset = await placeCaretAtParagraphStart(
			editor,
			editor.getByText(untouched, { exact: true }),
		);
		await selectTextRange(editor, offset + untouched.length - 1, offset + 1);
		await page.keyboard.press('ControlOrMeta+z');
		await expect(redo).toBeEnabled();
		await expect(editor.getByText(openingText(1), { exact: true })).toBeInViewport();
		await expect
			.poll(() => editor.evaluate((node) => node.ownerDocument.getSelection()?.toString()))
			.toBe(untouched.slice(1, -1));

		await expect
			.poll(() => selectionOffsets(editor))
			.toEqual({ anchor: offset + untouched.length - 2, focus: offset, collapsed: false });
		const opening = await placeCaretAtParagraphStart(
			editor,
			editor.getByText(openingText(1), { exact: true }),
		);
		await selectTextRange(editor, opening + 4, opening);
		await page.keyboard.press('ControlOrMeta+Shift+z');
		await expect(editor.getByText(`x${openingText(1)}`, { exact: true })).toBeInViewport();
		await expect
			.poll(() => selectionOffsets(editor))
			.toEqual({ anchor: 1, focus: 1, collapsed: true });
	});

	test('Cmd+Down reaches the final paragraph without reading intervening chapters', async ({
		page,
	}) => {
		const ending = 'Last sentence of Chapter 12.';
		const prose = 'At sunset the water shone and the boats turned toward the familiar harbor. ';
		const body = Array.from({ length: 192 }, (_, index) =>
			paragraph(text(`${index + 1}. ${prose.repeat(5)}`)),
		);
		const finalBody = authoredDocument(...body, pageBreak, paragraph(text(ending)));
		const calls = await mockProjectHistory(page, {
			documents: new Map([[chapters[11].id, finalBody]]),
		});
		await page.goto('/');
		const project = await openProject(page);
		const { editor } = project;
		async function expectManuscriptEnd(): Promise<void> {
			await editor.focus();
			await page.keyboard.press('Meta+ArrowDown');
			await expect(project.chapter(12)).toHaveAttribute('aria-current', 'true');
			const finalParagraph = editor.getByText(ending, { exact: true });
			await expect(finalParagraph).toBeInViewport();
			const paper = finalParagraph.locator('xpath=ancestor::div[@data-index][1]');
			await expect
				.poll(async () => Number(await paper.getAttribute('data-index')))
				.toBeGreaterThan(12);
			await expect
				.poll(() => readViewport(editor))
				.toMatchObject({
					paragraph: ending,
					prefix: ending,
					collapsed: true,
					focused: true,
				});
		}
		await page.evaluate((id) => {
			const positions: number[] = [];
			function record(event: Event): void {
				const target = event.target;
				if (
					target instanceof HTMLElement &&
					target.matches('.viewport') &&
					target.querySelector(`[data-chapter-start="${id}"]`)
				) {
					positions.push(target.scrollTop);
				}
			}
			document.addEventListener('scroll', record, true);
			Reflect.set(window, 'endJumpPositions', positions);
			Reflect.set(window, 'stopMeasuringEndJump', () =>
				document.removeEventListener('scroll', record, true),
			);
		}, chapters[11].id);
		await expectManuscriptEnd();
		const finish = await readViewport(editor);
		const readPositions = () =>
			page.evaluate(() => Reflect.get(window, 'endJumpPositions') as number[]);
		expect(finish.scrollTop).toBeGreaterThan(0);
		await expect.poll(readPositions).toContain(finish.scrollTop);
		await page.evaluate(() => Reflect.get(window, 'stopMeasuringEndJump')());
		const positions = await readPositions();
		for (const top of positions) {
			expect(Math.min(Math.abs(top), Math.abs(top - finish.scrollTop))).toBeLessThanOrEqual(1);
		}
		expect(chapterReads(calls)).toEqual([chapters[0].id, chapters[11].id]);
		await jump(project, 11);
		const sameEditor = await rememberEditor(editor);
		await expectManuscriptEnd();
		await sameEditor();
		await jump(project, 1);
		await expectManuscriptEnd();
		expect(chapterReads(calls)).toEqual([chapters[0].id, chapters[11].id, chapters[10].id]);
		expect(historyWrites(calls)).toEqual([]);
	});

	test('Cmd+Up reaches the manuscript opening without reading intervening chapters', async ({
		page,
	}) => {
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const project = await openProject(page);
		const { editor } = project;
		async function expectManuscriptStart(): Promise<void> {
			await editor.focus();
			await page.keyboard.press('Meta+ArrowUp');
			await expect(project.chapter(1)).toHaveAttribute('aria-current', 'true');
			await expect(editor.getByText(openingText(1), { exact: true })).toBeInViewport();
			await expect
				.poll(() => readViewport(editor))
				.toMatchObject({
					paragraph: openingText(1),
					prefix: '',
					collapsed: true,
					focused: true,
					scrollTop: 0,
				});
		}
		await jump(project, 12);
		await expectManuscriptStart();
		expect(chapterReads(calls)).toEqual([chapters[0].id, chapters[11].id]);
		await jump(project, 2);
		const sameEditor = await rememberEditor(editor);
		await expectManuscriptStart();
		await sameEditor();
		expect(chapterReads(calls)).toEqual([chapters[0].id, chapters[11].id, chapters[1].id]);
		expect(historyWrites(calls)).toEqual([]);
	});

	test('Cmd+Down keeps the current view and caret if the final chapter read fails', async ({
		page,
	}) => {
		const calls = await mockProjectHistory(page, { failChapter: chapters[11].id });
		await page.goto('/');
		const project = await openProject(page);
		const { editor, workspace } = project;
		await editor.focus();
		const start = await placeCaretAtParagraphStart(
			editor,
			editor.getByText(openingText(1), { exact: true }),
		);
		await selectTextRange(editor, start + 4, start + 4);
		const before = await readViewport(editor);
		const sameEditor = await rememberEditor(editor);
		await page.keyboard.press('Meta+ArrowDown');
		await expect(workspace.getByRole('alert')).toContainText('Mock chapter read refused.');
		await sameEditor();
		await expect(project.chapter(1)).toHaveAttribute('aria-current', 'true');
		expect(await readViewport(editor)).toEqual(before);
		expect(chapterReads(calls)).toEqual([chapters[0].id, chapters[11].id]);
		expect(historyWrites(calls)).toEqual([]);
	});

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
		await expectMarker(project.revision(root), 'Published');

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
		expect(recordedChanges(calls)).toEqual([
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

	test('synthetic composition blocks Save and revision navigation and records only confirmed text', async ({
		page,
	}) => {
		const probe = await captureFixture(page);
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const project = await openProject(page);
		const { editor, undo, redo } = project;
		const baseline = 'x' + openingText(1);
		const opening = editor.locator('p').first();
		const previous = project.revision(root);
		await project.history.click();
		await typePrefix(page, editor, 1, 'x');
		await expectMarker(project.revision(firstEdit), 'Current');
		await expectMarker(previous, 'Published');
		await expect(previous).toBeEnabled();
		await expect(await openFile(page, 'Update Project Files')).toBeEnabled();
		await page.keyboard.press('Escape');
		await editor.focus();
		await placeCaretAtParagraphStart(editor, opening);

		await editor.dispatchEvent('compositionstart');
		await simulateCompositionInput(editor, baseline, '取り消し', 'update');
		expect(await probe.capture()).toMatchObject({ sequence: 1, edits: [] });
		await expect(opening).toHaveText('取り消し' + baseline);
		await expect(undo).toBeDisabled();
		await expect(redo).toBeDisabled();
		await expect(previous).toBeDisabled();
		// These shortcut attempts reach the app without ending the synthetic composition.
		await expect(editor).toBeFocused();
		await page.keyboard.press('ControlOrMeta+s');
		await page.keyboard.press('ControlOrMeta+z');
		await page.keyboard.press('ControlOrMeta+Shift+z');
		await expect(await openFile(page, 'Update Project Files')).toBeDisabled();
		await page.keyboard.press('Escape');
		await editor.focus();
		await expect(opening).toHaveText('取り消し' + baseline);
		await expectMarker(project.revision(firstEdit), 'Current');
		await expectMarker(previous, 'Published');
		expect(historyWrites(calls).map(({ command }) => command)).toEqual([commands.record]);

		// A canceled input method restores the original DOM text before compositionend.
		await simulateCompositionInput(editor, baseline, '', 'cancel');
		await editor.dispatchEvent('compositionend', { bubbles: true, data: '' });
		await expect(undo).toBeEnabled();
		await expect(previous).toBeEnabled();
		await expect(opening).toHaveText(baseline);
		expect(await probe.capture()).toMatchObject({ sequence: 1, edits: [] });
		// Save flushes any pending draft, so the next composition cannot mask a canceled edit.
		await chooseFile(page, 'Update Project Files');
		await expectMarker(project.revision(firstEdit), 'Published');
		expect(argsFor(calls, commands.record)).toHaveLength(1);
		await editor.focus();
		await placeCaretAtParagraphStart(editor, opening);

		await editor.dispatchEvent('compositionstart');
		await simulateCompositionInput(editor, baseline, 'にほ', 'update');
		await expect(opening).toHaveText('にほ' + baseline);
		await simulateCompositionInput(editor, baseline, '日本語', 'confirm');
		await editor.dispatchEvent('compositionend', { bubbles: true, data: '日本語' });
		await expect(opening).toHaveText('日本語' + baseline);
		await expectMarker(project.revision(alternate), 'Current');
		expect(await probe.status()).toEqual({ sequence: 2, submitted: 2, serialized: 0 });
		await chooseFile(page, 'Update Project Files');
		await expectMarker(project.revision(alternate), 'Published');
		expect(recordedChanges(calls)).toEqual([
			{
				baseCommit: root,
				chapters,
				edits: [{ id: chapters[0].id, document: fixtureDocument(1, 'x') }],
				retiredChapterIds: [],
			},
			{
				baseCommit: firstEdit,
				chapters,
				edits: [{ id: chapters[0].id, document: fixtureDocument(1, '日本語x') }],
				retiredChapterIds: [],
			},
		]);
		expect(argsFor(calls, commands.save)).toEqual([
			{ attempt: expect.any(String), baseCommit: root, currentCommit: firstEdit },
			{ attempt: expect.any(String), baseCommit: firstEdit, currentCommit: alternate },
		]);
		expect(argsFor(calls, 'local_project_save')).toEqual([]);
		expect(argsFor(calls, commands.move)).toEqual([]);
	});

	test('moving Project Outline keeps the paged editor mounted and Basic Menu formatting records in Git', async ({
		page,
	}) => {
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const project = await openProject(page);
		const { editor } = project;
		const expectSameEditor = await rememberEditor(editor);
		await moveOutlineToRightDock(page);
		await jump(project, 2);
		await expectSameEditor();
		expect(historyWrites(calls)).toEqual([]);

		const opening = openingText(2);
		const openingBlock = editor.getByText(opening, { exact: true });
		await editor.focus();
		const start = await placeCaretAtParagraphStart(editor, openingBlock);
		await selectTextRange(editor, start, start + opening.length);
		await page.getByRole('button', { name: 'Add Bold to text.', exact: true }).click();
		await expect(editor.locator('strong')).toHaveText(opening);
		await expectSameEditor();
		await project.history.click();
		await expectMarker(project.revision(firstEdit), 'Current');
		const formatted = authoredDocument(paragraph(text(opening, 'bold')));
		expect(recordedChanges(calls)).toEqual([
			{
				baseCommit: root,
				chapters,
				edits: [{ id: chapters[1].id, document: formatted }],
				retiredChapterIds: [],
			},
		]);
		await project.undo.click();
		await expectMarker(project.revision(root), 'Current');
		await expect(editor.getByText(opening, { exact: true })).toBeVisible();
		await expect(editor.locator('strong')).toHaveCount(0);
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
			await expect(workspace.getByText('Updating project files…', { exact: true })).toBeVisible();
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
		await expectMarker(project.revision(firstEdit), 'Published');
		await expectMarker(project.revision(root), 'Current');
	});

	test('Check File Update confirms the pinned revision after a lost reply and leaves later typing separately undoable', async ({
		page,
	}) => {
		const held = Promise.withResolvers<void>();
		const calls = await mockProjectHistory(page, { holdSave: held.promise, loseSaveReply: true });
		await page.goto('/');
		const project = await openProject(page);
		const { editor, workspace } = project;
		const opening = openingText(1);
		const check = workspace.getByRole('button', { name: 'Check File Update', exact: true });
		await project.history.click();
		await expectMarker(project.revision(root), 'Published');
		await typePrefix(page, editor, 1, 'x');

		try {
			await page.keyboard.press('ControlOrMeta+s');
			await expect
				.poll(() => argsFor(calls, commands.save))
				.toEqual([{ attempt: expect.any(String), baseCommit: root, currentCommit: firstEdit }]);
			await expect(workspace.getByText('Updating project files…', { exact: true })).toBeVisible();
			await expect(editor).toBeFocused();
			await page.keyboard.press('y');
			await expect(editor.getByText('xy' + opening, { exact: true })).toBeVisible();
		} finally {
			held.resolve();
		}

		await expect(
			workspace.getByText('The last project file update is unconfirmed.', { exact: true }),
		).toBeVisible();
		await expect(workspace.getByRole('alert')).toContainText(
			'Mock Save reply lost after publication.',
		);
		await expectMarker(project.revision(root), 'Published');
		const [save] = argsFor(calls, commands.save);
		await check.click();
		await expect(check).toHaveCount(0);
		await expectMarker(project.revision(firstEdit), 'Published');
		expect(argsFor(calls, commands.check)).toEqual([{ attempt: save?.attempt, baseCommit: root }]);
		await expect(
			workspace.getByText('Project files are out of date.', { exact: true }),
		).toBeVisible();
		await expect(editor.getByText('xy' + opening, { exact: true })).toBeVisible();

		await project.undo.click();
		await expect(editor.getByText('x' + opening, { exact: true })).toBeVisible();
		await expectMarker(project.revision(firstEdit), 'Current');
		await expect(workspace.getByText('Project files are current.', { exact: true })).toBeVisible();
		expect(recordedChanges(calls)).toEqual([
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
		await expectMarker(project.revision(firstEdit), 'Published');
		await expect(
			workspace.getByText('Project files are out of date.', { exact: true }),
		).toBeVisible();
		expect(argsFor(calls, commands.save)).toEqual([save]);
		expect(argsFor(calls, 'local_project_save')).toEqual([]);
	});

	test('Settings sits above the top docked formatting toolbar', async ({ page }) => {
		await mockProjectHistory(page);
		await page.goto('/');
		const settings = page.getByRole('button', { name: 'Settings', exact: true });
		const toolbar = page
			.locator('[data-dock="WINDOW_BLOCK_START"]')
			.getByRole('button', { name: /bold/i });
		await expect(toolbar).toBeVisible();
		const button = await settings.boundingBox();
		const formatting = await toolbar.boundingBox();
		if (!button || !formatting) {
			throw new Error('Expected the Settings and formatting buttons to have layout boxes.');
		}
		expect(button.y + button.height).toBeLessThanOrEqual(formatting.y);
	});

	test('disabling the docked Revision History plugin keeps Undo and Redo working', async ({
		page,
	}) => {
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const project = await openProject(page);
		const { editor, history, undo, redo } = project;
		await expect(
			page
				.locator('[data-dock="INLINE_END"]')
				.locator('summary')
				.filter({ hasText: /^Revision History$/ }),
		).toBeVisible();
		await typePrefix(page, editor, 1, 'x');
		await history.click();
		await expectMarker(project.revision(firstEdit), 'Current');
		await toggleBundledPlugin(page, 'Revision History', false);
		await expect(history).toHaveCount(0);
		await expect(undo).toBeEnabled();
		await editor.focus();
		await page.keyboard.press('ControlOrMeta+z');
		await expect(editor.getByText(openingText(1), { exact: true })).toBeVisible();
		await redo.click();
		await expect(editor.getByText('x' + openingText(1), { exact: true })).toBeVisible();
		await toggleBundledPlugin(page, 'Revision History', true);
		await history.click();
		await expectMarker(project.revision(firstEdit), 'Current');
		expect(argsFor(calls, commands.record)).toHaveLength(1);
	});

	test('the bundled scheduler needs fresh project consent and stops when revoked', async ({
		page,
	}) => {
		await page.clock.install();
		const held = Promise.withResolvers<void>();
		const calls = await mockProjectHistory(page, { holdSave: held.promise });
		await page.goto('/');
		const project = await openProject(page);
		const { editor, workspace } = project;
		const name = 'Project File Update Scheduler';
		const manager = workspaceSettings(page);
		const scheduler = manager.getByRole('region', { name, exact: true });
		const consent = manager.getByRole('checkbox', {
			name: "Allow this plugin to update this project's files",
		});
		const outOfDate = workspace.getByText('Project files are out of date.', { exact: true });
		await openWorkspaceSettings(page, 'Plugins');
		await expect(scheduler).toHaveCount(0);
		await closeWorkspaceSettings(page);
		await typePrefix(page, editor, 1, 'x');
		await expect(outOfDate).toBeVisible();
		await toggleBundledPlugin(page, name, true);
		await openWorkspaceSettings(page, 'Plugins');
		await expect(consent).not.toBeChecked();
		await page.clock.fastForward(5_000);
		expect(argsFor(calls, commands.save)).toHaveLength(0);

		await consent.check();
		await closeWorkspaceSettings(page);
		try {
			await page.clock.fastForward(5_000);
			await expect.poll(() => argsFor(calls, commands.save)).toHaveLength(1);
			await openWorkspaceSettings(page, 'Plugins');
			await manager.getByRole('button', { name: 'Request File Update Now', exact: true }).click();
			await closeWorkspaceSettings(page);
			await page.clock.fastForward(5_000);
			expect(argsFor(calls, commands.save)).toHaveLength(1);
		} finally {
			held.resolve();
		}
		await expect(workspace.getByText('Project files are current.', { exact: true })).toBeVisible();
		expect(argsFor(calls, commands.save)).toEqual([
			{ attempt: expect.any(String), baseCommit: root, currentCommit: firstEdit },
		]);
		await openWorkspaceSettings(page, 'Plugins');
		await manager.getByRole('button', { name: 'Request File Update Now', exact: true }).click();
		await closeWorkspaceSettings(page);
		expect(argsFor(calls, commands.save)).toHaveLength(1);

		await openWorkspaceSettings(page, 'Plugins');
		await consent.uncheck();
		await closeWorkspaceSettings(page);
		await jump(project, 2);
		await typePrefix(page, editor, 2, 'y');
		await expect(outOfDate).toBeVisible();
		await page.clock.fastForward(5_000);
		expect(argsFor(calls, commands.save)).toHaveLength(1);

		await openWorkspaceSettings(page, 'Plugins');
		await consent.check();
		await closeWorkspaceSettings(page);
		await toggleBundledPlugin(page, name, false);
		await openWorkspaceSettings(page, 'Plugins');
		await expect(scheduler).toHaveCount(0);
		await closeWorkspaceSettings(page);
		await page.clock.fastForward(5_000);
		expect(argsFor(calls, commands.save)).toHaveLength(1);
		await toggleBundledPlugin(page, name, true);
		await openWorkspaceSettings(page, 'Plugins');
		await expect(consent).not.toBeChecked();
		await consent.check();
		await closeWorkspaceSettings(page);
		await chooseFile(page, 'Close Project');
		await expect(editor).toHaveCount(0);
		await page.clock.fastForward(5_000);
		expect(argsFor(calls, commands.save)).toHaveLength(1);
		await openProject(page);
		await openWorkspaceSettings(page, 'Plugins');
		await expect(consent).not.toBeChecked();
		await page.clock.fastForward(5_000);
		expect(argsFor(calls, commands.save)).toHaveLength(1);
	});

	test('automatic project file updates are opt-in, serialized, and remembered on reopen', async ({
		page,
	}) => {
		await page.clock.install();
		const held = Promise.withResolvers<void>();
		const calls = await mockProjectHistory(page, { holdSave: held.promise });
		await page.goto('/');
		const project = await openProject(page);
		const { editor, workspace } = project;
		const settings = workspaceSettings(page);
		const enabled = settings.getByRole('checkbox', { name: 'Update files automatically' });
		const seconds = settings.getByRole('spinbutton', { name: 'Interval in seconds' });
		await openWorkspaceSettings(page);
		await expect(enabled).not.toBeChecked();
		await closeWorkspaceSettings(page);
		await typePrefix(page, editor, 1, 'x');
		await expect.poll(() => argsFor(calls, commands.record)).toHaveLength(1);
		await page.clock.fastForward(60_000);
		expect(argsFor(calls, commands.save)).toHaveLength(0);

		try {
			await openWorkspaceSettings(page);
			await enabled.check();
			await seconds.fill('2');
			await settings.getByRole('button', { name: 'Apply File Update Settings' }).click();
			await expect(
				settings.getByText('Automatic file updates check every 2 seconds.'),
			).toBeVisible();
			await closeWorkspaceSettings(page);
			await page.clock.fastForward(2_000);
			await expect.poll(() => argsFor(calls, commands.save)).toHaveLength(1);
			await page.clock.fastForward(6_000);
			expect(argsFor(calls, commands.save)).toHaveLength(1);
		} finally {
			held.resolve();
		}
		await expect(workspace.getByText('Project files are current.')).toBeVisible();
		await page.clock.fastForward(6_000);
		expect(argsFor(calls, commands.save)).toHaveLength(1);
		expect(argsFor(calls, 'local_project_set_file_update_interval')).toEqual([{ seconds: 2 }]);

		await chooseFile(page, 'Close Project');
		await expect(editor).toHaveCount(0);
		await openProject(page);
		await openWorkspaceSettings(page);
		await expect(enabled).toBeChecked();
		await expect(seconds).toHaveValue('2');
		await closeWorkspaceSettings(page);
		await jump(project, 2);
		await typePrefix(page, editor, 2, 'y');
		await expect.poll(() => argsFor(calls, commands.record)).toHaveLength(2);
		await expect(workspace.getByText('Project files are out of date.')).toBeVisible();
		await page.clock.fastForward(2_000);
		await expect
			.poll(() => argsFor(calls, commands.save).map((args) => args?.currentCommit))
			.toEqual([firstEdit, alternate]);
	});

	test('automatic project file updates pause on conflict and do not retry after a check', async ({
		page,
	}) => {
		await page.clock.install();
		const calls = await mockProjectHistory(page, {
			fileUpdateInterval: 2,
			refuseFileUpdates: true,
		});
		await page.goto('/');
		const { editor, workspace } = await openProject(page);
		await typePrefix(page, editor, 1, 'x');
		await expect.poll(() => argsFor(calls, commands.record)).toHaveLength(1);
		await expect(workspace.getByText('Project files are out of date.')).toBeVisible();
		await page.clock.fastForward(2_000);
		const check = workspace.getByRole('button', { name: 'Check File Update' });
		await expect(check).toBeVisible();
		await check.click();
		await expect(
			workspace.getByText('The project files were not updated. You can try again.'),
		).toBeVisible();
		const settings = await openWorkspaceSettings(page);
		await expect(settings.getByText(/Automatic file updates are paused/)).toBeVisible();
		await closeWorkspaceSettings(page);
		await page.clock.fastForward(8_000);
		expect(argsFor(calls, commands.save)).toHaveLength(1);
		await expect(editor.getByText('x' + openingText(1), { exact: true })).toBeVisible();
	});

	test('Update Project Files publishes the active revision after Undo and Redo', async ({
		page,
	}) => {
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const project = await openProject(page);
		const { editor, workspace } = project;
		const update = 'Update Project Files';
		const current = workspace.getByText('Project files are current.', { exact: true });
		await typePrefix(page, editor, 1, 'x');
		await chooseFile(page, update);
		await expect(current).toBeVisible();

		await project.undo.click();
		await expect(editor.getByText(openingText(1), { exact: true })).toBeVisible();
		expect(argsFor(calls, commands.save)).toHaveLength(1);
		await chooseFile(page, update);
		await expect(current).toBeVisible();

		await project.redo.click();
		await expect(editor.getByText('x' + openingText(1), { exact: true })).toBeVisible();
		expect(argsFor(calls, commands.save)).toHaveLength(2);
		await chooseFile(page, update);
		await expect(current).toBeVisible();
		await expect(await openFile(page, update)).toBeDisabled();
		expect(argsFor(calls, commands.record)).toHaveLength(1);
		expect(argsFor(calls, commands.save)).toEqual([
			{ attempt: expect.any(String), baseCommit: root, currentCommit: firstEdit },
			{ attempt: expect.any(String), baseCommit: firstEdit, currentCommit: root },
			{ attempt: expect.any(String), baseCommit: root, currentCommit: firstEdit },
		]);
	});

	test('preview reads a revision chapter without activating or publishing it', async ({ page }) => {
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const project = await openProject(page);
		const { editor } = project;
		await typePrefix(page, editor, 1, 'x');
		await project.history.click();
		await expectMarker(project.revision(firstEdit), 'Current');
		const sameEditor = await rememberEditor(editor);
		await page
			.getByRole('button', { name: `Preview revision ${root.slice(0, 8)}`, exact: true })
			.click();
		const dialog = page.getByRole('dialog', { name: 'Revision preview', exact: true });
		const body = dialog.getByRole('region', { name: 'Read-only chapter', exact: true });
		await expect(body.getByText(openingText(1), { exact: true })).toBeVisible();
		await expect(body.locator('[contenteditable]')).toHaveCount(0);
		await dialog
			.getByRole('combobox', { name: 'Chapter in this revision' })
			.selectOption(chapters[1].id);
		await expect(body.getByText(openingText(2), { exact: true })).toBeVisible();
		await dialog.getByRole('button', { name: 'Close Preview' }).click();
		await expect(dialog).not.toBeVisible();
		await sameEditor();
		await expect(editor.getByText('x' + openingText(1), { exact: true })).toBeVisible();
		await expectMarker(project.revision(firstEdit), 'Current');
		expect(argsFor(calls, commands.move)).toHaveLength(0);
		expect(argsFor(calls, commands.save)).toHaveLength(0);
		expect(argsFor(calls, 'local_project_preview_history')).toEqual([
			{ commit: root, preferredChapter: chapters[0].id },
			{ commit: root, preferredChapter: chapters[1].id },
		]);
		await page.reload();
		await openProject(page);
		await expect(editor.getByText('x' + openingText(1), { exact: true })).toBeVisible();
	});

	test('reopening restores the active alternate without publishing it', async ({ page }) => {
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
		await expectMarker(project.revision(root), 'Published');
		await chooseFile(page, 'Update Project Files');
		await expectMarker(project.revision(firstEdit), 'Published');
		expect(argsFor(calls, commands.save)).toEqual([
			{ attempt: expect.any(String), baseCommit: root, currentCommit: firstEdit },
		]);
		expect(argsFor(calls, commands.record)).toHaveLength(2);
		expect(argsFor(calls, 'local_project_save')).toEqual([]);

		await project.revision(alternate).click();
		await expectMarker(project.revision(alternate), 'Current');
		await expect(editor.getByText('y' + openingText(1), { exact: true })).toBeVisible();
		await expectMarker(project.revision(firstEdit), 'Published');
		await chooseFile(page, 'Close Project');
		await expect(editor).toHaveCount(0);
		await openProject(page);
		await expect(editor.getByText('y' + openingText(1), { exact: true })).toBeVisible();
		await project.history.click();
		await expectMarker(project.revision(alternate), 'Current');
		await expectMarker(project.revision(firstEdit), 'Published');
		expect(argsFor(calls, 'local_project_open')).toHaveLength(2);
		expect(argsFor(calls, commands.save)).toHaveLength(1);
		await chooseFile(page, 'Update Project Files');
		await expectMarker(project.revision(alternate), 'Published');
		expect(argsFor(calls, commands.save).at(-1)).toEqual({
			attempt: expect.any(String),
			baseCommit: firstEdit,
			currentCommit: alternate,
		});
	});

	test('adding, renaming, and moving a chapter record separate Undo steps', async ({ page }) => {
		const probe = await captureFixture(page);
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const project = await openProject(page);
		const { editor, outline } = project;
		await jump(project, 2);
		await outline.getByRole('button', { name: 'Add Chapter', exact: true }).click();
		const added = outline.getByRole('button', { name: 'Chapter 13', exact: true });
		await expect(added).toHaveAttribute('aria-current', 'true');
		await expect.poll(() => recordedChanges(calls)).toHaveLength(1);
		const sameEditor = await rememberEditor(editor);
		await outline.getByRole('button', { name: 'Rename Chapter', exact: true }).click();
		const title = outline.getByRole('textbox', { name: 'Chapter title', exact: true });
		await title.fill('Interlude');
		await title.press('Enter');
		const interlude = outline.getByRole('button', { name: 'Interlude', exact: true });
		await expect(interlude).toHaveAttribute('aria-current', 'true');
		await sameEditor();
		const titles = outline.getByRole('listitem');
		await expect(titles.nth(2)).toHaveText('Interlude');
		await outline.getByRole('button', { name: 'Move Down', exact: true }).click();
		await expect(titles.nth(2)).toHaveText('Chapter 3');
		await expect(titles.nth(3)).toHaveText('Interlude');
		await expect(interlude).toHaveAttribute('aria-current', 'true');
		await expect.poll(() => recordedChanges(calls)).toHaveLength(3);
		expect(await probe.capture()).toMatchObject({ generation: 3, sequence: 3, edits: [] });
		const changes = recordedChanges(calls);
		for (const change of changes.slice(1)) {
			expect(change.edits).toEqual([]);
		}

		await project.undo.click();
		await expect(titles.nth(2)).toHaveText('Interlude');
		await project.undo.click();
		await expect(titles.nth(2)).toHaveText('Chapter 13');
		await project.undo.click();
		await expect(added).toHaveCount(0);
		await expect(titles).toHaveCount(chapters.length);
		await expect(outline.getByRole('button', { name: 'Chapter 2', exact: true })).toHaveAttribute(
			'aria-current',
			'true',
		);
		expect(recordedChanges(calls)).toHaveLength(3);
		expect(argsFor(calls, commands.save)).toHaveLength(0);
	});

	test('Close records pending edits and reopens after Undo without publishing files', async ({
		page,
	}) => {
		const calls = await mockProjectHistory(page);
		await page.goto('/');
		const project = await openProject(page);
		const { editor } = project;
		await typePrefix(page, editor, 1, 'x');
		await chooseFile(page, 'Close Project');
		await expect(editor).toHaveCount(0);
		await expect.poll(() => argsFor(calls, commands.record)).toHaveLength(1);
		await openProject(page);
		await expect(editor.getByText('x' + openingText(1), { exact: true })).toBeVisible();
		await project.undo.click();
		await expect(editor.getByText(openingText(1), { exact: true })).toBeVisible();
		await chooseFile(page, 'Close Project');
		await expect(editor).toHaveCount(0);
		await openProject(page);
		await expect(editor.getByText(openingText(1), { exact: true })).toBeVisible();
		await project.history.click();
		await expect(project.revision(firstEdit)).toBeVisible();
		await expectMarker(project.revision(root), 'Current');
		expect(argsFor(calls, commands.save)).toHaveLength(0);
	});

	for (const laterEdit of [false, true]) {
		const scenario = laterEdit ? 'with pending edits and a lost reply' : 'after a refused write';
		test(`exit after an unconfirmed file update closes without prompting ${scenario}`, async ({
			page,
		}) => {
			const held = Promise.withResolvers<void>();
			const calls = await mockProjectHistory(page, {
				holdSave: held.promise,
				refuseFileUpdates: !laterEdit,
				loseSaveReply: laterEdit,
			});
			await page.goto('/');
			const { editor, workspace } = await openProject(page);
			await typePrefix(page, editor, 1, 'x');
			try {
				await page.keyboard.press('ControlOrMeta+s');
				await expect(workspace.getByText('Updating project files…', { exact: true })).toBeVisible();
				if (laterEdit) {
					await page.keyboard.press('y');
					await expect(editor.getByText('xy' + openingText(1), { exact: true })).toBeVisible();
				}
			} finally {
				held.resolve();
			}
			await expect(workspace.getByRole('alert')).toContainText(
				'Could not confirm the project file update',
			);
			await page.evaluate(() => Reflect.get(window, 'emitLocalProjectExit')());
			await expect.poll(() => argsFor(calls, 'local_project_finish_exit')).toHaveLength(1);
			await expect(page.getByRole('dialog')).toHaveCount(0);
			const lifecycle = calls.filter(({ command }) =>
				[commands.record, 'local_project_close', 'local_project_finish_exit'].includes(command),
			);
			const records = Array.from({ length: laterEdit ? 2 : 1 }, () => commands.record);
			expect(lifecycle.map(({ command }) => command)).toEqual([
				...records,
				'local_project_close',
				'local_project_finish_exit',
			]);
			expect(argsFor(calls, commands.check)).toHaveLength(0);
			expect(argsFor(calls, commands.save)).toHaveLength(1);
			const reopened = await openProject(page);
			const prefix = laterEdit ? 'xy' : 'x';
			await expect(editor.getByText(prefix + openingText(1), { exact: true })).toBeVisible();
			await reopened.history.click();
			await expectMarker(reopened.revision(laterEdit ? firstEdit : root), 'Published');
		});
	}

	test('Close keeps the draft open when recording fails', async ({ page }) => {
		const calls = await mockProjectHistory(page, { fail: 'record' });
		await page.goto('/');
		const { editor, workspace } = await openProject(page);
		const opening = editor.getByText(openingText(1), { exact: true });
		await placeCaretAtParagraphStart(editor, opening);
		await page.keyboard.insertText('x');
		await page.keyboard.press('ControlOrMeta+k');
		await expect(workspace.getByText(/Could not confirm recording the revision/)).toBeVisible();
		await expect(editor.getByText('x' + openingText(1), { exact: true })).toBeVisible();
		expect(argsFor(calls, 'local_project_close')).toHaveLength(0);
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
			await expect(await openFile(page, 'Update Project Files')).toBeDisabled();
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
