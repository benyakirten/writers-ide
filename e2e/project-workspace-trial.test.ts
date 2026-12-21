import { expect, test, type Locator } from '@playwright/test';

const editableEditor = '.ProseMirror[contenteditable="true"]';
const openLabel = 'Open sample project preview';
const showLabel = 'Show sample project preview';
const closeLabel = 'Close sample project preview';

async function expectPaginatedPreview(preview: Locator) {
	await expect(preview).toBeVisible();
	const renderer = preview.locator('.ProseMirror');
	await expect(renderer).toHaveAttribute('contenteditable', 'false');
	await expect(renderer).toHaveJSProperty('isContentEditable', false);
	const heading = renderer.getByRole('heading', { level: 2, name: 'Harbor approach', exact: true });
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
	for (const name of ['Sample project', 'Authored chapter', 'Page preview']) {
		const region = page.getByRole('region', { name, exact: true, includeHidden: true });
		await expect(region).toHaveCount(0);
	}
});

test('the opt-in sample preview switches and closes without replacing the edited original', async ({
	page,
}) => {
	await page.goto('/?project-workspace-trial=1');
	const editor = page.locator(editableEditor);
	const open = page.getByRole('button', { name: openLabel, exact: true });
	const show = page.getByRole('button', { name: showLabel, exact: true });
	const close = page.getByRole('button', { name: closeLabel, exact: true });
	const workspace = page.getByRole('region', { name: 'Sample project', exact: true });
	const outline = workspace.getByLabel('Project outline', { exact: true });
	const authored = workspace.getByRole('region', { name: 'Authored chapter', exact: true });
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
	const authoredHeading = authored.getByRole('heading', { name: 'Harbor approach', exact: true });
	const authoredLine = authored.getByText('The next passage starts here.', { exact: true });
	await expect(authoredHeading).toBeVisible();
	await expect(authoredLine).toBeVisible();
	await expect(authoredHeading).toHaveJSProperty('isContentEditable', false);
	await expect(authoredLine).toHaveJSProperty('isContentEditable', false);
	await expectPaginatedPreview(preview);
	const firstPreviewRegion = await preview.elementHandle();
	const firstPreviewNode = await renderer.elementHandle();
	await expectOriginalEditorPreserved();

	const previewHeading = renderer.getByRole('heading', { name: 'Harbor approach', exact: true });
	await previewHeading.click();
	await expect(editor).not.toBeFocused();
	const rejectedEdit = 'Rejected preview edit marker';
	await page.keyboard.insertText(rejectedEdit);
	await expect(renderer).not.toContainText(rejectedEdit);
	await expect(editor).not.toContainText(rejectedEdit);
	await expect(previewHeading).toHaveText('Harbor approach');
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
	await show.click();
	await expectPaginatedPreview(preview);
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
	await expect(currentChapter).toBeVisible();
	await expectOriginalEditorPreserved();
	await close.click();
	await expect(workspace).toHaveCount(0);
	await expect(open).toBeFocused();
	await expectOriginalEditorPreserved();
});
