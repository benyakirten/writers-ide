import { expect, test, type Page, type Locator } from '@playwright/test';

type ViewSnapshot = {
	viewId: string;
	documentId: string;
	text: string;
	doc: unknown;
	selection: unknown;
	marks: string[];
	undo: number;
	plugins: number;
	baselinePlugins: number;
	editable: boolean;
	composing: boolean;
	mounted: boolean;
	sameDOM: boolean;
	capturedDoc: boolean;
	capturedSelection: boolean;
	capturedMarks: boolean;
	capturedPluginState: boolean;
	pages: number;
	settled: boolean;
};
type Snapshot = {
	confirmed: boolean;
	prepared: boolean;
	closed: boolean;
	cleanupAtShutdown: boolean;
	samePromise: boolean;
	sameCapture: boolean;
	synchronousCutoff: boolean;
	queuedDone: boolean;
	jobsAtCutoff: number;
	handlers: number;
	appends: number;
	handlersAtCutoff: number;
	appendsAtCutoff: number;
	jobs: number;
	buffers: { id: string; name: string }[];
	componentPinned: boolean;
	visible: boolean;
	captureFrozen: boolean;
	capturedBuffers: { id: string; name: string }[];
	capturedViews: { viewId: string; documentId: string }[];
	unavailable: boolean;
	adapterErrors: unknown[];
	views: ViewSnapshot[];
};
const click = (page: Page, name: string) => page.getByRole('button', { name, exact: true }).click();
const editors = (page: Page) => page.locator('.workspace .ProseMirror');
// The fixture registers the app's Meta+B binding on every platform.
const boldShortcut = 'Meta+b';
async function inspect(page: Page): Promise<Snapshot> {
	await click(page, 'Inspect discard fence');
	await expect(page.getByTestId('discard-fence-error')).toBeEmpty();
	return JSON.parse((await page.getByTestId('discard-fence-state').textContent())!);
}
async function settle(page: Page) {
	await expect
		.poll(
			async () => {
				const state = await inspect(page);
				return (
					state.views.length === 2 && state.views.every((view) => view.settled) && state.jobs === 0
				);
			},
			{ timeout: 15000 },
		)
		.toBe(true);
	return inspect(page);
}
async function modelContains(page: Page, index: number, text: string) {
	await expect.poll(async () => (await inspect(page)).views[index].text).toContain(text);
}

// Synthetic events exercise ProseMirror's DOM-observer ordering. They do not
// emulate an OS input method or establish native composition settlement.
async function compositionDOM(editor: Locator, text: string, sampleAtEnd = false) {
	await editor.evaluate(
		(element, { value, sampleAtEnd }) => {
			const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
			const node = walker.nextNode();
			if (!node) {
				throw new Error('Expected sample text');
			}
			node.textContent = value + node.textContent;
			const range = document.createRange();
			range.setStart(node, value.length);
			range.collapse(true);
			const selection = window.getSelection()!;
			selection.removeAllRanges();
			selection.addRange(range);
			element.dispatchEvent(
				new InputEvent('input', {
					bubbles: true,
					inputType: 'insertCompositionText',
					data: value,
					isComposing: true,
				}),
			);
			if (sampleAtEnd) {
				element.dispatchEvent(
					new CompositionEvent('compositionend', { bubbles: true, data: value }),
				);
				const inspect = document.querySelector<HTMLButtonElement>(
					'[data-testid="inspect-discard-fence"]',
				);
				if (!inspect) {
					throw new Error('Missing model inspection control');
				}
				inspect.click();
			}
		},
		{ value: text, sampleAtEnd },
	);
}
async function endComposition(editor: Locator, text: string) {
	await editor.dispatchEvent('compositionend', { data: text });
}

test.beforeEach(async ({ page }) => {
	await page.goto('/?case=discard-fence');
	await expect(page.getByTestId('discard-fence-fixture')).toBeVisible();
	await expect(editors(page)).toHaveCount(2);
	await expect(
		page.getByRole('button', { name: 'Prepare test session', exact: true }),
	).toBeVisible();
	await settle(page);
	await expect
		.poll(async () => {
			const state = await inspect(page);
			return state.views.every((view) => view.plugins > view.baselinePlugins);
		})
		.toBe(true);
});

test('preparation keeps typing, formatting and synthetic composition live; Cancel preserves accepted input', async ({
	page,
}) => {
	const initial = await inspect(page);
	expect(initial.unavailable).toBe(false);
	expect(initial.adapterErrors).toEqual([]);
	expect(initial.views.every((view) => view.pages > 1)).toBe(true);
	await click(page, 'Prepare test session');
	await expect.poll(async () => (await inspect(page)).prepared).toBe(true);
	await click(page, 'Focus first start');
	await page.keyboard.type('before-cancel ');
	await page.keyboard.type('bold-marker');
	await page.keyboard.down('Shift');
	for (let index = 0; index < 'bold-marker'.length; index++) {
		await page.keyboard.press('ArrowLeft');
	}
	await page.keyboard.up('Shift');
	await page.keyboard.press(boldShortcut);
	await modelContains(page, 0, 'before-cancel bold-marker');
	const formatted = await inspect(page);
	expect(JSON.stringify(formatted.views[0].doc).includes('"type":"bold"')).toBe(true);

	await click(page, 'Focus second start');
	await editors(page).nth(1).dispatchEvent('compositionstart', { data: '' });
	await compositionDOM(editors(page).nth(1), 'COMPOSITION-BEFORE-CANCEL');
	// Programmatic button activation avoids making blur an artificial completion signal.
	await page
		.getByRole('button', { name: 'Cancel test preparation', exact: true })
		.evaluate((button: HTMLButtonElement) => button.click());
	await endComposition(editors(page).nth(1), 'COMPOSITION-BEFORE-CANCEL');
	await modelContains(page, 1, 'COMPOSITION-BEFORE-CANCEL');
	const resumed = await settle(page);
	expect(resumed.confirmed).toBe(false);
	expect(resumed.prepared).toBe(false);
	expect(resumed.views.every((view) => view.editable && view.sameDOM)).toBe(true);
	expect(resumed.views[0].text).toContain('before-cancel bold-marker');
	await click(page, 'Focus second start');
	await page.keyboard.type('after-cancel ');
	await modelContains(page, 1, 'after-cancel ');
	// A fresh preparation proves that Cancel released the real session handle.
	await click(page, 'Prepare test session');
	await expect.poll(async () => (await inspect(page)).prepared).toBe(true);
});

test('confirmation captures both views once, removes pagination jobs and rejects queued roots before handlers or appends', async ({
	page,
}) => {
	await click(page, 'Focus first start');
	await page.keyboard.type('accepted-first ');
	await click(page, 'Focus second start');
	await page.keyboard.type('accepted-second ');
	await settle(page);
	const before = await inspect(page);
	await click(page, 'Queue roots and confirm');
	await expect.poll(async () => (await inspect(page)).queuedDone).toBe(true);
	const captured = await inspect(page);
	expect(captured).toMatchObject({
		confirmed: true,
		synchronousCutoff: true,
		samePromise: true,
		sameCapture: true,
		captureFrozen: true,
		jobs: 0,
	});
	expect(captured.jobsAtCutoff).toBeGreaterThan(0);
	expect(captured.capturedBuffers).toEqual(before.buffers);
	expect(captured.capturedViews).toEqual(
		before.views.map(({ viewId, documentId }) => ({ viewId, documentId })),
	);
	expect(captured.handlers).toBe(captured.handlersAtCutoff);
	expect(captured.appends).toBe(captured.appendsAtCutoff);
	for (const [index, view] of captured.views.entries()) {
		expect(view).toMatchObject({
			editable: false,
			capturedDoc: true,
			capturedSelection: true,
			capturedMarks: true,
			mounted: true,
			sameDOM: true,
		});
		expect(view.doc).toEqual(before.views[index].doc);
		expect(view.selection).toEqual(before.views[index].selection);
		await expect(editors(page).nth(index)).toHaveAttribute('contenteditable', 'false');
		await editors(page).nth(index).click();
		await page.keyboard.type('REJECTED-KEYBOARD');
		await page.keyboard.press(boldShortcut);
	}
	// Give browser input, source notifications and pagination frames a chance to run.
	await page.evaluate(
		() =>
			new Promise<void>((resolve) =>
				requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
			),
	);
	const after = await inspect(page);
	expect(after.views.map((view) => view.doc)).toEqual(captured.views.map((view) => view.doc));
	expect(after.handlers).toBe(captured.handlersAtCutoff);
	expect(after.appends).toBe(captured.appendsAtCutoff);
	expect(after.jobs).toBe(0);
});

test('ending synthetic composition can precede model acceptance without a close cutoff', async ({
	page,
}) => {
	await settle(page);
	await click(page, 'Focus first start');
	const editor = editors(page).nth(0);
	const output = page.getByTestId('discard-fence-state');
	const inspectModel = page.getByTestId('inspect-discard-fence');
	const marker = 'COMPOSITION-NOT-YET-IN-MODEL';
	await editor.dispatchEvent('compositionstart', { data: '' });
	await inspectModel.dispatchEvent('click');
	const started: Snapshot = JSON.parse((await output.textContent()) ?? 'null');
	expect(started.views[0].composing).toBe(true);

	// Sample in the same JS turn, after compositionend handlers return and without blurring.
	await compositionDOM(editor, marker, true);
	const atEnd: Snapshot = JSON.parse((await output.textContent()) ?? 'null');
	expect(atEnd).toMatchObject({ prepared: false, confirmed: false });
	expect(atEnd.views[0].composing).toBe(false);
	expect(atEnd.views[0].text).not.toContain(marker);
	await expect(editor).toContainText(marker);
	await expect
		.poll(async () => {
			await inspectModel.dispatchEvent('click');
			const later: Snapshot = JSON.parse((await output.textContent()) ?? 'null');
			return later.views[0].text;
		})
		.toContain(marker);
});

test('synthetic composition accepted before confirmation is captured; events delivered after cutoff cannot change the model', async ({
	page,
}) => {
	await click(page, 'Focus first start');
	const editor = editors(page).nth(0);
	await editor.dispatchEvent('compositionstart', { data: '' });
	await compositionDOM(editor, 'ACCEPTED-COMPOSITION');
	await endComposition(editor, 'ACCEPTED-COMPOSITION');
	await modelContains(page, 0, 'ACCEPTED-COMPOSITION');
	await settle(page);
	await editor.dispatchEvent('compositionstart', { data: '' });
	await page
		.getByRole('button', { name: 'Confirm test discard', exact: true })
		.evaluate((button: HTMLButtonElement) => button.click());
	await expect.poll(async () => (await inspect(page)).captureFrozen).toBe(true);
	const captured = await inspect(page);
	await compositionDOM(editor, 'REJECTED-COMPOSITION');
	await endComposition(editor, 'REJECTED-COMPOSITION');
	await page.evaluate(() => new Promise<void>((resolve) => setTimeout(resolve, 100)));
	const after = await inspect(page);
	expect(after.views[0].doc).toEqual(captured.views[0].doc);
	expect(after.views[0].text).toContain('ACCEPTED-COMPOSITION');
	expect(after.views[0].text).not.toContain('REJECTED-COMPOSITION');
	expect(after.handlers).toBe(captured.handlersAtCutoff);
	expect(after.views.every((view) => view.capturedDoc && !view.editable)).toBe(true);
});

test('metadata removal pins MainView mounts; actual session shutdown removes formatting without removing writing or history', async ({
	page,
}) => {
	await click(page, 'Prepare test session');
	await expect.poll(async () => (await inspect(page)).prepared).toBe(true);
	await click(page, 'Focus first start');
	await page.keyboard.type('retained-bold-writing');
	await page.keyboard.down('Shift');
	for (let index = 0; index < 'retained-bold-writing'.length; index++) {
		await page.keyboard.press('ArrowLeft');
	}
	await page.keyboard.up('Shift');
	await page.keyboard.press(boldShortcut);
	await modelContains(page, 0, 'retained-bold-writing');
	await click(page, 'Focus first start');
	await click(page, 'Set stored typing mark');
	await settle(page);
	await click(page, 'Confirm test discard');
	await expect.poll(async () => (await inspect(page)).captureFrozen).toBe(true);
	const captured = await inspect(page);
	expect(captured.views[0].marks).toContain('italic');
	expect(JSON.stringify(captured.views[0].doc).includes('"type":"bold"')).toBe(true);
	expect(captured.views[0].undo).toBeGreaterThan(0);
	await click(page, 'Remove presentation metadata');
	await expect(editors(page)).toHaveCount(2);
	const pinned = await inspect(page);
	expect(pinned).toMatchObject({ componentPinned: true, visible: true });
	expect(pinned.buffers).toEqual(captured.buffers);
	expect(pinned.views.every((view) => view.sameDOM && view.mounted)).toBe(true);
	await click(page, 'Shutdown real session');
	await expect.poll(async () => (await inspect(page)).closed).toBe(true);
	const cleaned = await inspect(page);
	expect(cleaned.cleanupAtShutdown).toBe(true);
	for (const [index, view] of cleaned.views.entries()) {
		expect(view.plugins).toBe(view.baselinePlugins);
		expect(view.plugins).toBeLessThan(captured.views[index].plugins);
		expect(view).toMatchObject({
			capturedDoc: true,
			capturedSelection: true,
			capturedMarks: true,
			capturedPluginState: true,
			sameDOM: true,
			mounted: true,
			editable: false,
		});
		expect(view.doc).toEqual(captured.views[index].doc);
		expect(view.undo).toBe(captured.views[index].undo);
	}
	expect(cleaned.jobs).toBe(0);
	await expect(editors(page)).toHaveCount(2);
	await expect(page.getByTestId('discard-fence-error')).toBeEmpty();
});
