import { expect, test, type Locator } from '@playwright/test';

const editableEditor = '.ProseMirror[contenteditable="true"]';
const openLabel = 'Open sample project';
const showLabel = 'Show sample project';
const closeLabel = 'Close sample project';
const originalHeading = 'Harbor approach';
const editedHeading = 'New harbor approach';

async function expectPaginatedPreview(preview: Locator, chapterHeading = originalHeading) {
	await expect(preview).toBeVisible();
	const renderer = preview.locator('.ProseMirror');
	await expect(renderer).toHaveAttribute('contenteditable', 'false');
	await expect(renderer).toHaveJSProperty('isContentEditable', false);
	const heading = renderer.getByRole('heading', { level: 2, name: chapterHeading, exact: true });
	await expect(heading.and(renderer.locator('h2'))).toBeVisible();
	const pages = renderer.locator('.prosemirror-page');
	await expect(pages).toHaveCount(2);
	await expect(pages.first().locator('.prosemirror-page-end:last-child')).toHaveCount(1);
	await expect(pages.last()).toContainText('The next passage starts here.');
}

test('the default route has the editable editor and no project trial controls', async ({
	page,
}) => {
	await page.goto('/');
	const editor = page.locator(editableEditor);
	await expect(editor).toBeEditable();
	await expect(editor).toContainText('CASE 01');
	for (const name of [openLabel, showLabel, closeLabel]) {
		const button = page.getByRole('button', { name, exact: true, includeHidden: true });
		await expect(button).toHaveCount(0);
	}
	for (const name of ['Sample project', 'Authored chapter', 'Page preview', 'Simulated save']) {
		const region = page.getByRole('region', { name, exact: true, includeHidden: true });
		await expect(region).toHaveCount(0);
	}
});

test('the sample draft and preview switch independently of the original editor', async ({
	page,
}) => {
	await page.goto('/?project-workspace-trial=1');
	const editor = page.locator(editableEditor).filter({ hasText: 'CASE 01' });
	const open = page.getByRole('button', { name: openLabel, exact: true });
	const show = page.getByRole('button', { name: showLabel, exact: true });
	const close = page.getByRole('button', { name: closeLabel, exact: true });
	const workspace = page.getByRole('region', { name: 'Sample project', exact: true });
	const outline = workspace.getByLabel('Project outline', { exact: true });
	const authored = workspace.getByRole('region', { name: 'Authored chapter', exact: true });
	const draft = authored.getByRole('textbox', { name: 'Edit Chapter Five', exact: true });
	const preview = workspace.getByRole('region', { name: 'Page preview', exact: true });
	const renderer = preview.locator('.ProseMirror');

	await expect(editor).toContainText('CASE 01');
	await expect(open).toBeVisible();
	await expect(workspace).toHaveCount(0);
	const originalEditor = await editor.elementHandle();
	const localEdit = 'Local workspace draft marker';
	await editor.focus();
	const isMac = await page.evaluate(() => navigator.userAgent.toLowerCase().includes('mac'));
	await page.keyboard.press(isMac ? 'Meta+ArrowUp' : 'Control+Home');
	await page.keyboard.insertText(`${localEdit} `);

	async function expectOriginalEditorPreserved() {
		await expect(editor).toBeEditable();
		await expect(editor).toContainText(localEdit);
		await expect(editor).not.toContainText(editedHeading);
		expect(await editor.evaluate((node, original) => node === original, originalEditor)).toBe(true);
	}

	await expectOriginalEditorPreserved();
	await open.click();
	await expect(workspace).toBeVisible();
	const sampleTab = page.locator('.tab').filter({ has: workspace });
	const sampleTabNode = await sampleTab.elementHandle();
	expect(
		await sampleTab.evaluate((tab, original) => {
			const editorTab = original.closest('.tab');
			return editorTab !== tab && editorTab?.parentElement === tab.parentElement;
		}, originalEditor),
	).toBe(true);
	await expect(outline).toBeVisible();
	for (const label of ['Harbor series', 'Book One', 'Chapter Five']) {
		await expect(outline.getByText(label, { exact: true })).toBeVisible();
	}
	const currentChapter = outline.locator(
		'[aria-current]:not([aria-current="false"]):not([aria-current=""])',
	);
	await expect(currentChapter).toHaveText('Chapter Five');
	const authoredHeading = draft.locator('h2');
	const authoredLine = draft.getByText('The next passage starts here.', { exact: true });
	await expect(close).toHaveAccessibleDescription(
		'Closing the sample discards its edits. Nothing is saved.',
	);
	await expect(draft).toBeEditable();
	await expect(authoredHeading).toHaveText(originalHeading);
	await expect(authoredLine).toBeVisible();
	await expect(draft.locator('.prosemirror-page')).toHaveCount(0);
	await expect(draft.locator('hr[data-authored-page-break]')).toHaveCount(1);
	await expectPaginatedPreview(preview);
	const draftNode = await draft.elementHandle();
	await draft.focus();
	await page.keyboard.press('Shift+ArrowRight');
	await page.keyboard.insertText('New h');
	await expect(authoredHeading).toHaveText(editedHeading);
	await expectPaginatedPreview(preview, editedHeading);
	const firstPreviewRegion = await preview.elementHandle();
	const firstPreviewNode = await renderer.elementHandle();
	await expectOriginalEditorPreserved();

	const previewHeading = renderer.getByRole('heading', { name: editedHeading, exact: true });
	await previewHeading.click();
	await expect(renderer).toBeFocused();
	const rejectedEdit = 'Rejected preview edit marker';
	await page.keyboard.insertText(rejectedEdit);
	await expect(renderer).not.toContainText(rejectedEdit);
	await expect(editor).not.toContainText(rejectedEdit);
	await expect(previewHeading).toHaveText(editedHeading);
	await expect(draft).not.toContainText(rejectedEdit);
	await expect(authoredLine).toBeVisible();

	await editor.focus();
	await expect(editor).toBeFocused();
	await expect(preview).toHaveCount(0);
	await expect.poll(() => firstPreviewRegion.evaluate((node) => node.isConnected)).toBe(false);
	await expect.poll(() => firstPreviewNode.evaluate((node) => node.isConnected)).toBe(false);
	await expect(workspace).toBeVisible();
	await expect(currentChapter).toBeVisible();
	expect(await sampleTab.evaluate((node, original) => node === original, sampleTabNode)).toBe(true);
	await expectOriginalEditorPreserved();

	// Preview presence and the launcher label expose which tab is active.
	await expect(show).toBeVisible();
	await expect(authoredHeading).toHaveText(editedHeading);
	await draft.focus();
	await expectPaginatedPreview(preview, editedHeading);
	await expect(show).toHaveCount(0);
	await editor.focus();
	await show.click();
	await expectPaginatedPreview(preview, editedHeading);
	await expect(authoredHeading).toHaveText(editedHeading);
	expect(await draft.evaluate((node, original) => node === original, draftNode)).toBe(true);
	expect(await renderer.evaluate((node, first) => node === first, firstPreviewNode)).toBe(false);
	await expect(renderer).not.toContainText(rejectedEdit);
	await expectOriginalEditorPreserved();

	await close.click();
	await expect(workspace).toHaveCount(0);
	await expect.poll(() => sampleTabNode.evaluate((node) => node.isConnected)).toBe(false);
	await expect(open).toBeFocused();
	await expect(show).toHaveCount(0);
	await expect(close).toHaveCount(0);
	await expectOriginalEditorPreserved();

	await open.click();
	await expectPaginatedPreview(preview);
	await expect(authoredHeading).toHaveText(originalHeading);
	await expect(currentChapter).toBeVisible();
	await expectOriginalEditorPreserved();
	await close.click();
	await expect(workspace).toHaveCount(0);
	await expect(open).toBeFocused();
	await expectOriginalEditorPreserved();
});

test('a chapter beyond the preview size limit remains editable', async ({ page }) => {
	await page.goto('/?project-workspace-trial=1');
	await page.getByRole('button', { name: openLabel, exact: true }).click();
	const draft = page.getByRole('textbox', { name: 'Edit Chapter Five', exact: true });
	const preview = page.getByRole('region', { name: 'Page preview', exact: true });
	await expectPaginatedPreview(preview);

	const longEdit = 'Extra draft text. '.repeat(125);
	await draft.focus();
	await page.keyboard.insertText(longEdit);
	await expect(preview.getByRole('status')).toContainText('too long for this sample preview');
	await expect(preview.locator('.ProseMirror')).toHaveCount(0);
	await expect(draft).toBeEditable();
	await expect(draft).toContainText(longEdit.trim());
	await page.keyboard.insertText('Still editing. ');
	await expect(draft).toContainText('Still editing.');
});

test('a paused simulated save receives the captured chapter while editing continues', async ({
	page,
}) => {
	await page.goto('/?project-workspace-trial=1');
	await page.getByRole('button', { name: openLabel, exact: true }).click();
	const original = page.locator(editableEditor).filter({ hasText: 'CASE 01' });
	const draft = page.getByRole('textbox', { name: 'Edit Chapter Five', exact: true });
	const preview = page.getByRole('region', { name: 'Page preview', exact: true });
	const save = page.getByRole('region', { name: 'Simulated save', exact: true });
	const start = save.getByRole('button', { name: 'Start simulated save' });
	const complete = save.getByRole('button', { name: 'Complete simulated save' });
	const status = save.getByRole('status');
	const receipt = save.getByLabel('Captured authored document');

	await draft.focus();
	await page.keyboard.insertText('A: ');
	await expect(status).toContainText('Draft revision 1 is pending.');
	await start.click();
	await expect(status).toContainText('Simulated write paused at revision 1.');
	await expect(start).toBeDisabled();

	await original.focus();
	await expect(preview).toHaveCount(0);
	await expect(status).toContainText('Simulated write paused at revision 1.');
	await draft.focus();
	await page.keyboard.insertText('B: ');
	const laterHeading = 'A: B: Harbor approach';
	await expectPaginatedPreview(preview, laterHeading);
	await expect(status).toContainText('Draft revision 2 is pending.');

	// Resolve the simulated writer without the pointer click itself moving focus.
	await complete.evaluate((button: HTMLButtonElement) => button.click());
	await expect(draft).toBeFocused();
	await expect(status).toContainText('Simulated write completed for revision 1.');
	await expect(status).toContainText('Draft revision 2 is pending.');
	await expectPaginatedPreview(preview, laterHeading);
	await save.getByText('Last simulated write: revision 1', { exact: true }).click();
	const captured = await receipt.innerText();
	expect(JSON.parse(captured)).toEqual({
		type: 'doc',
		content: [
			{
				type: 'heading',
				attrs: { level: 2 },
				content: [{ type: 'text', text: 'A: Harbor approach' }],
			},
			{
				type: 'paragraph',
				content: [{ type: 'text', text: 'The harbor lights came into view just before dawn.' }],
			},
			{ type: 'pageEnd' },
			{ type: 'paragraph', content: [{ type: 'text', text: 'The next passage starts here.' }] },
		],
	});

	await start.click();
	await complete.click();
	await expect(status).toContainText('Simulated write completed for revision 2.');
	await expect(status).toContainText('Draft revision 2 has no pending edits.');
	await expect(receipt).toContainText(laterHeading);
});

test('a simulated failure is retryable and closing cancels a paused request', async ({ page }) => {
	await page.goto('/?project-workspace-trial=1');
	const open = page.getByRole('button', { name: openLabel, exact: true });
	const close = page.getByRole('button', { name: closeLabel, exact: true });
	const draft = page.getByRole('textbox', { name: 'Edit Chapter Five', exact: true });
	const save = page.getByRole('region', { name: 'Simulated save', exact: true });
	const start = save.getByRole('button', { name: 'Start simulated save' });
	const complete = save.getByRole('button', { name: 'Complete simulated save' });
	const status = save.getByRole('status');

	await open.click();
	await start.click();
	await complete.click();
	await expect(status).toContainText('Simulated write completed for revision 0.');

	await draft.focus();
	await page.keyboard.insertText('Retry this edit. ');
	await start.click();
	await save.getByRole('button', { name: 'Fail simulated save' }).click();
	await expect(status).toContainText('Simulated write failed for revision 1.');
	await expect(status).toContainText('Draft revision 1 is pending.');
	await expect(save.getByText('Last simulated write: revision 0', { exact: true })).toBeVisible();
	await expect(draft).toContainText('Retry this edit.');

	await start.click();
	await complete.click();
	await expect(status).toContainText('Simulated write completed for revision 1.');
	await start.click();
	await expect(status).toContainText('Simulated write paused at revision 1.');
	await close.click();
	await expect(open).toBeFocused();
	await open.click();
	await expect(status).toContainText('No simulated write has completed.');
	await expect(status).toContainText('Draft revision 0 has no pending edits.');
	await expect(complete).toHaveCount(0);
	await expect(draft.locator('h2')).toHaveText(originalHeading);
});
