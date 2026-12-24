import { expect, test, type Page } from '@playwright/test';
import chapterSample from '../../../e2e/fixtures/word-processing/authored-save-source-chapter.json' with { type: 'json' };
import type { Catalog, Payload, SaveRequest } from './protocol';

type Live = {
	revision: number;
	stored: number;
	authored: string;
	displayed: string;
	secondChapter: string;
	notes: { id: string; text: string }[];
	busy: boolean;
	pending: boolean;
	needsRetry: boolean;
	point: number;
	undo: number;
	redo: number;
	selection: { anchor: number; head: number };
};

const secondSeed = 'Chapter Six begins on the far shore.';

type SaveProbe = { holdRevisionOffset?: number; loseReceipt?: boolean };

async function startProject(
	page: Page,
	paste = false,
	autosave = false,
	saveProbe: SaveProbe = {},
): Promise<Live> {
	const options = {
		seed: secondSeed,
		pasteSeed: paste ? JSON.stringify(chapterSample) : null,
		autosave,
		saveProbe,
	};
	await page.addInitScript(({ seed, pasteSeed, autosave, saveProbe }) => {
		window.__WIDE_PROJECT_SESSION__ = true;
		window.__WIDE_PROJECT_SESSION_PASTE__ = pasteSeed !== null;
		window.__WIDE_PROJECT_SESSION_AUTOSAVE__ = autosave;
		const defaultChapter = JSON.stringify([
			{
				type: 'paragraph',
				attrs: { indent: 2, align: 'start' },
				content: [
					{
						type: 'text',
						text: 'The harbor is quiet before the first ferry. '.repeat(34).trimEnd(),
						marks: [{ type: 'bold' }],
					},
				],
			},
			{ type: 'pageEnd' },
			{
				type: 'paragraph',
				attrs: { indent: 2, align: 'start' },
				content: [{ type: 'text', text: 'After the explicit page break.' }],
			},
		]);
		const chapter = pasteSeed ?? defaultChapter;
		const initial: { catalog: Catalog; payloads: readonly Payload[]; history?: string } = {
			catalog: {
				revision: 11,
				items: [
					{
						id: 'chapter',
						parentId: null,
						title: 'Chapter Five',
						position: 0,
						format: 'application/vnd.wide.fixture-authored-blocks+json',
						formatVersion: 1,
					},
					{
						id: 'chapter-6',
						parentId: null,
						title: 'Chapter Six',
						position: 1,
						format: 'text/plain',
						formatVersion: 1,
					},
				],
				references: [],
			},
			payloads: [
				{ id: 'chapter', bytes: Array.from(new TextEncoder().encode(chapter)) },
				{ id: 'chapter-6', bytes: Array.from(new TextEncoder().encode(seed)) },
			],
		};
		const storageKey = 'project-session-test-disk';
		const saved = sessionStorage.getItem(storageKey);
		let stored: typeof initial = saved ? JSON.parse(saved) : initial;
		let release: (() => void) | undefined;
		window.__TAURI__ = {
			core: {
				async invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
					switch (command) {
						case 'read_project_snapshot':
							return structuredClone(stored) as T;
						case 'save_snapshot': {
							const request = structuredClone(args?.request) as SaveRequest;
							if (release || request.expectedRevision !== stored.catalog.revision) {
								throw new Error('Invalid overlapping or stale write');
							}
							const heldRevision = initial.catalog.revision + (saveProbe.holdRevisionOffset ?? -1);
							if (args?.pause || request.catalog.revision === heldRevision) {
								await new Promise<void>((resolve) => {
									release = resolve;
								});
							}
							if (args?.fail) {
								throw new Error('Injected write failure');
							}
							const next = {
								catalog: request.catalog,
								payloads: request.payloads,
								history: request.history,
							};
							sessionStorage.setItem(storageKey, JSON.stringify(next));
							stored = next;
							if (saveProbe.loseReceipt) {
								throw new Error('Injected lost receipt after commit');
							}
							return { revision: stored.catalog.revision, writeMs: 0 } as T;
						}
						case 'save_status':
							return { paused: Boolean(release) } as T;
						case 'release_save': {
							const unpause = release;
							release = undefined;
							unpause?.();
							return undefined as T;
						}
						default:
							throw new Error(`Unexpected fixture command: ${command}`);
					}
				},
			},
		};
	}, options);
	await page.goto('/');
	await expect(page.locator('#project-combine')).toBeEnabled();
	const opened = await snapshot(page);
	expect(opened.secondChapter).toBe(secondSeed);
	return opened;
}

async function snapshot(page: Page): Promise<Live> {
	const output = page.locator('#project-summary');
	await expect(output).not.toHaveText('');
	return JSON.parse((await output.textContent()) ?? '');
}

async function expectReopened(page: Page, expected: Live): Promise<void> {
	await page.locator('#project-reopen').click();
	const output = page.locator('#project-reopened');
	await expect
		.poll(async () => JSON.parse((await output.textContent()) || 'null'))
		.toEqual({
			revision: expected.revision,
			doc: expected.authored,
			secondChapter: expected.secondChapter,
			notes: expected.notes,
			undoDepth: expected.undo,
		});
}

async function typeFixtureKey(page: Page, key: string): Promise<void> {
	await page.locator('#project-keyboard').click();
	await expect(page.locator('.ProseMirror')).toBeFocused();
	await page.keyboard.type(key);
}

async function expectPaused(page: Page): Promise<void> {
	await expect
		.poll(async () => {
			await page.locator('#project-check-pause').click();
			return page.locator('#project-native-status').textContent();
		})
		.toBe('Native write paused.');
}

async function saveWithPause(page: Page): Promise<void> {
	await page.locator('#project-pause').check();
	await page.locator('#project-save').click();
	await expectPaused(page);
}

async function expectCloseReload(page: Page, control: string, expected: Live): Promise<void> {
	await Promise.all([
		page.waitForEvent('framenavigated', { predicate: (frame) => frame === page.mainFrame() }),
		page.locator(control).click(),
	]);
	await expect(page.locator('#project-action-status')).toHaveText('Generated chapters opened.');
	expect(await snapshot(page)).toMatchObject({
		revision: expected.revision,
		stored: expected.revision,
		authored: expected.authored,
		secondChapter: expected.secondChapter,
		notes: expected.notes,
		point: expected.point,
		undo: expected.undo,
	});
}

for (const blocker of ['Chapter Five', 'Chapter Six', 'note'] as const) {
	test(`Save and close refuses pending ${blocker} input`, async ({ page }) => {
		const initial = await startProject(page);
		await page.locator('#project-combine').click();
		const field = page.locator(blocker === 'note' ? '#project-note' : '#project-second-chapter');
		if (blocker === 'Chapter Five') {
			await page.locator('#project-keyboard').click();
		} else {
			await field.fill('Unapplied draft.');
		}
		await page.locator('#project-save-close').click();
		await expect(page.locator('#project-close-status')).toContainText('before closing');
		if (blocker === 'Chapter Five') {
			await expect(page.locator('.ProseMirror')).toHaveAttribute('contenteditable', 'true');
		} else {
			await expect(field).toHaveValue('Unapplied draft.');
		}
		expect(await snapshot(page)).toMatchObject({
			revision: initial.revision + 1,
			stored: initial.revision,
			busy: false,
		});
		await expectReopened(page, initial);
	});
}

test('Save and close waits for the queued revision and reopens its Undo fork', async ({ page }) => {
	const initial = await startProject(page, false, false, { holdRevisionOffset: 4 });
	await typeFixtureKey(page, 'Z');
	const alternate = await snapshot(page);
	await page.locator('#project-undo').click();
	await page.locator('#project-combine').click();
	const captured = await snapshot(page);
	await saveWithPause(page);
	await page.locator('#project-second-chapter').fill('Chapter Six accepted during save.');
	await page.locator('#project-edit-second').click();
	const target = await snapshot(page);
	expect(target.revision).toBe(initial.revision + 4);
	await page.locator('#project-save-close').click();
	await expect(page.locator('#project-save-close')).toBeDisabled();
	await page.locator('#project-release').click();
	await expect.poll(async () => (await snapshot(page)).stored).toBe(captured.revision);
	await expectPaused(page);
	await expect(page.locator('#project-close-status')).toContainText(
		`Waiting for revision ${target.revision}`,
	);
	await expectReopened(page, captured);
	await expectCloseReload(page, '#project-release', target);
	await page.locator(`#project-history-${alternate.point}`).click();
	expect(await snapshot(page)).toMatchObject({
		authored: alternate.authored,
		notes: [],
		point: alternate.point,
	});
});

for (const reason of ['accepted edit', 'temporary draft', 'temporary armed input'] as const) {
	test(`Save and close cancels reload after ${reason}`, async ({ page }) => {
		await startProject(page);
		await page.locator('#project-combine').click();
		await saveWithPause(page);
		const draft = page.locator('#project-second-chapter');
		await draft.fill('Accepted before requesting close.');
		await page.locator('#project-edit-second').click();
		await page.locator('#project-save-close').click();
		if (reason === 'accepted edit') {
			await page.locator('#project-undo').click();
		} else if (reason === 'temporary draft') {
			await draft.fill('Unapplied draft.');
			await draft.fill('Accepted before requesting close.');
		} else {
			await page.locator('#project-keyboard').click();
			const current = await snapshot(page);
			await page.locator(`#project-history-${current.point}`).click();
			await expect(page.locator('.ProseMirror')).toHaveAttribute('contenteditable', 'false');
			expect((await snapshot(page)).revision).toBe(current.revision);
		}
		const latest = await snapshot(page);
		await page.locator('#project-release').click();
		await expect(page.locator('#project-restart')).toBeEnabled();
		await expect(page.locator('#project-close-status')).toContainText('editing resumed');
		await expectReopened(page, latest);
		await expectCloseReload(page, '#project-save-close', latest);
	});
}

for (const lostReceipt of [false, true]) {
	test(`Save and close requires retry after ${lostReceipt ? 'a lost receipt' : 'rollback'}`, async ({
		page,
	}) => {
		const initial = await startProject(page, false, false, { loseReceipt: lostReceipt });
		await page.locator('#project-combine').click();
		const target = await snapshot(page);
		if (!lostReceipt) {
			await page.locator('#project-fail').check();
		}
		const close = page.locator('#project-save-close');
		await close.click();
		await expect(close).toHaveText('Retry Save and close');
		await expect(page.locator('#project-close-status')).toContainText(
			'Project stayed open. Retry required',
		);
		expect(await snapshot(page)).toMatchObject({
			revision: target.revision,
			stored: initial.revision,
			needsRetry: true,
		});
		await expectReopened(page, lostReceipt ? target : initial);
		if (!lostReceipt) {
			await page.locator('#project-note').fill('A later accepted edit before retry.');
			await page.locator('#project-edit-note').click();
		}
		await expectCloseReload(page, '#project-save-close', await snapshot(page));
	});
}

test('autosave ignores a Chapter Six draft until the project accepts it', async ({ page }) => {
	await page.clock.install();
	const initial = await startProject(page, false, true);
	const draft = page.locator('#project-second-chapter');
	await draft.fill('Unsubmitted draft.');
	await page.clock.runFor(5100);
	expect(await snapshot(page)).toMatchObject({
		revision: initial.revision,
		stored: initial.revision,
	});
	await page.locator('#project-edit-second').click();
	const edited = await snapshot(page);
	expect(edited).toMatchObject({ revision: initial.revision + 1, stored: initial.revision });
	await page.clock.runFor(1100);
	await expect.poll(async () => (await snapshot(page)).stored).toBe(edited.revision);
	await expectReopened(page, edited);
});

test('a saved cross-page rich-text paste reopens with its authored Undo and Redo', async ({
	page,
}) => {
	const before = await startProject(page, true);
	await page.locator('#project-paste-sample').click();
	await expect.poll(async () => (await snapshot(page)).revision).toBe(before.revision + 1);
	const after = await snapshot(page);
	const blocks = JSON.parse(after.authored) as { type: string; content?: unknown }[];
	expect(blocks.map((block) => block.type)).toEqual([
		'paragraph',
		'paragraph',
		'paragraph',
		'pageEnd',
		'paragraph',
	]);
	expect(blocks[0].content).toBeUndefined();
	expect(blocks[1].content).toMatchObject([
		{ type: 'text', text: 'The lantern glowHarbor order', marks: [{ type: 'bold' }] },
		{ type: 'text', text: ' stays.' },
	]);
	expect(blocks[2].content).toMatchObject([
		{ type: 'text', text: 'Keep the map', marks: [{ type: 'italic' }] },
		{ type: 'text', text: ' nearby.' },
		{
			type: 'text',
			text: expect.stringMatching(/^dge in the early mist/),
			marks: [{ type: 'italic' }],
		},
	]);
	expect(after).toMatchObject({
		undo: 1,
		point: 1,
		displayed: after.authored,
		secondChapter: before.secondChapter,
		notes: [],
	});
	await expectReopened(page, before);
	await page.locator('#project-save').click();
	await expect(page.locator('#project-restart')).toBeEnabled();
	await expectReopened(page, after);
	await page.locator('#project-restart').click();
	await expect(page.locator('#project-action-status')).toHaveText('Generated chapters opened.');
	await expect.poll(async () => (await snapshot(page)).stored).toBe(after.revision);
	const opened = await snapshot(page);
	expect(opened).toMatchObject({
		authored: after.authored,
		displayed: after.authored,
		undo: 1,
		point: 1,
	});
	await page.locator('#project-undo').click();
	expect(await snapshot(page)).toMatchObject({
		authored: before.authored,
		undo: 0,
		redo: 1,
		point: 0,
	});
	await page.locator('#project-redo').click();
	expect(await snapshot(page)).toMatchObject({
		authored: after.authored,
		undo: 1,
		redo: 0,
		point: 1,
	});
});

test('a paused save reopens its captured chapter and note without replacing live work', async ({
	page,
}) => {
	const initial = await startProject(page);
	await page.locator('#project-combine').click();
	const combined = await snapshot(page);
	expect(combined).toMatchObject({ revision: initial.revision + 1, undo: 1 });
	expect(combined.authored).toContain('#research-1');
	await page.locator('#project-undo').click();
	expect(await snapshot(page)).toMatchObject({
		revision: combined.revision + 1,
		authored: initial.authored,
		notes: [],
	});
	await page.locator('#project-redo').click();
	const captured = await snapshot(page);
	expect(captured.authored).toBe(combined.authored);

	await page.locator('#project-pause').check();
	await page.locator('#project-save').click();
	await expect.poll(async () => (await snapshot(page)).busy).toBe(true);
	await typeFixtureKey(page, 'Z');
	await expect.poll(async () => (await snapshot(page)).revision).toBe(captured.revision + 1);
	await page.locator('#project-note').fill('Edited note during save.');
	await page.locator('#project-edit-note').click();
	const newer = await snapshot(page);
	expect(newer.authored).toContain('Z');
	expect(newer.displayed).toBe(newer.authored);
	expect(newer.revision).toBe(captured.revision + 2);
	await expectReopened(page, initial);

	const note = page.locator('#project-note');
	await note.focus();
	await page.locator('#project-release').evaluate((control: HTMLButtonElement) => control.click());
	await expect.poll(async () => (await snapshot(page)).stored).toBe(captured.revision);
	await expect(note).toBeFocused();
	expect(await snapshot(page)).toMatchObject({
		revision: newer.revision,
		authored: newer.authored,
		notes: newer.notes,
		selection: newer.selection,
		secondChapter: newer.secondChapter,
		undo: newer.undo,
	});
	await expectReopened(page, captured);
	await page.locator('#project-save').click();
	await expect.poll(async () => (await snapshot(page)).stored).toBe(newer.revision);
	await expectReopened(page, newer);
});

test('a failed save preserves Undo and retry commits the removal after Undo', async ({ page }) => {
	const initial = await startProject(page);
	await page.locator('#project-combine').click();
	const combined = await snapshot(page);
	await page.locator('#project-fail').check();
	await page.locator('#project-save').click();
	await expect.poll(async () => (await snapshot(page)).needsRetry).toBe(true);
	expect(await snapshot(page)).toMatchObject({
		undo: 1,
		notes: combined.notes,
		stored: initial.revision,
	});
	await expectReopened(page, initial);
	await page.locator('#project-save').click();
	await expect.poll(async () => (await snapshot(page)).stored).toBe(combined.revision);
	await expectReopened(page, combined);
	await page.locator('#project-undo').click();
	const removed = await snapshot(page);
	expect(removed).toMatchObject({ authored: initial.authored, notes: [], redo: 1 });
	await page.locator('#project-save').click();
	await expect.poll(async () => (await snapshot(page)).stored).toBe(removed.revision);
	await expectReopened(page, removed);
});

test('a clean restart restores the active Undo branch and its alternate', async ({ page }) => {
	const initial = await startProject(page);
	expect(initial.point).toBe(0);
	await page.locator('#project-combine').click();
	await expect.poll(async () => (await snapshot(page)).point).toBe(1);
	const branchA = await snapshot(page);
	expect(branchA.authored).toContain('#research-1');
	expect(branchA.notes).toEqual([{ id: 'research-1', text: 'Check the harbor map.' }]);

	await page.locator('#project-undo').click();
	await expect.poll(async () => (await snapshot(page)).point).toBe(0);
	await typeFixtureKey(page, 'Q');
	await expect.poll(async () => (await snapshot(page)).point).toBe(2);
	const branchB = await snapshot(page);
	expect(branchB.authored).toContain('Q');
	expect(branchB).toMatchObject({ notes: [], undo: 1 });

	const restart = page.locator('#project-restart');
	await expect(restart).toBeDisabled();
	await page.locator('#project-save').click();
	await expect(restart).toBeEnabled();
	await Promise.all([page.waitForEvent('domcontentloaded'), restart.click()]);
	await expect(page.locator('#project-combine')).toBeEnabled();
	expect(await snapshot(page)).toMatchObject({
		revision: branchB.revision,
		stored: branchB.revision,
		point: branchB.point,
		undo: 1,
		authored: branchB.authored,
		displayed: branchB.authored,
		secondChapter: branchB.secondChapter,
		notes: branchB.notes,
	});

	await page.keyboard.press('ControlOrMeta+z');
	await expect.poll(async () => (await snapshot(page)).point).toBe(0);
	expect(await snapshot(page)).toMatchObject({ authored: initial.authored, notes: [] });
	await page.locator(`#project-history-${branchA.point}`).click();
	await expect.poll(async () => (await snapshot(page)).point).toBe(branchA.point);
	expect(await snapshot(page)).toMatchObject({
		authored: branchA.authored,
		displayed: branchA.authored,
		secondChapter: branchA.secondChapter,
		notes: branchA.notes,
		undo: 1,
	});
	await page.locator('#project-undo').click();
	await expect.poll(async () => (await snapshot(page)).point).toBe(0);
	expect(await snapshot(page)).toMatchObject({ authored: initial.authored, notes: [] });
});

test('previews and applies an alternate chapter without replacing the destination Chapter Six', async ({
	page,
}) => {
	await startProject(page);
	await page.locator('#project-combine').click();
	const source = await snapshot(page);
	expect(source.authored).toContain('#research-1');
	expect(source.notes).toHaveLength(1);
	await page.locator('#project-undo').click();
	await typeFixtureKey(page, 'Q');
	await expect.poll(async () => (await snapshot(page)).authored).toContain('Q');

	const second = page.locator('#project-second-chapter');
	const destinationText = 'Chapter Six continues inland.';
	await expect(second).toHaveValue(secondSeed);
	await second.fill(destinationText);
	await page.locator('#project-edit-second').click();
	const destination = await snapshot(page);
	expect(destination).toMatchObject({ secondChapter: destinationText, notes: [] });

	await page.locator(`#project-preview-${source.point}`).click();
	const previewSource = page.locator('#project-preview-source');
	const previewCurrent = page.locator('#project-preview-current');
	await expect(previewSource).toBeVisible();
	await expect(previewCurrent).toContainText('Q');
	await expect(previewSource).not.toContainText('Q');
	expect(await snapshot(page)).toEqual(destination);
	await expect(second).toHaveValue(destinationText);

	await page.locator('#project-apply-preview').click();
	const applied = await snapshot(page);
	expect(applied).toMatchObject({
		revision: destination.revision + 1,
		undo: destination.undo + 1,
		authored: source.authored,
		displayed: source.authored,
		notes: source.notes,
		secondChapter: destinationText,
	});
	await page.locator('#project-undo').click();
	expect(await snapshot(page)).toMatchObject({
		point: destination.point,
		authored: destination.authored,
		displayed: destination.authored,
		notes: [],
		secondChapter: destinationText,
	});
	await page.locator('#project-redo').click();
	const redone = await snapshot(page);
	expect(redone).toEqual({ ...applied, revision: applied.revision + 2 });

	const restart = page.locator('#project-restart');
	await expect(restart).toBeDisabled();
	await page.locator('#project-save').click();
	await expect(restart).toBeEnabled();
	await expectReopened(page, redone);
	await Promise.all([page.waitForEvent('domcontentloaded'), restart.click()]);
	await expect(page.locator('#project-note')).toBeEnabled();
	expect(await snapshot(page)).toMatchObject({ ...redone, stored: redone.revision });
	await expect(second).toHaveValue(destinationText);
});

async function downloadChapterCopy(page: Page, label: string, path: string): Promise<void> {
	const [download] = await Promise.all([
		page.waitForEvent('download'),
		page.getByRole('button', { name: label }).click(),
	]);
	await download.saveAs(path);
}

async function editDetachedCopy(
	page: Page,
	exportedPath: string,
	returnedPath: string,
	text: string,
) {
	const detached = await page.context().newPage();
	try {
		await detached.addInitScript(() => {
			window.__WIDE_PROJECT_SESSION__ = true;
		});
		await detached.goto('/');
		await expect(detached.locator('#project-save')).toBeDisabled();
		await detached.getByLabel('Open detached share file').setInputFiles(exportedPath);
		const chapter = detached.getByRole('region', { name: 'Detached Chapter Five' });
		await expect(chapter).toContainText('After the explicit page break.');
		await expect(chapter).not.toContainText(text);
		await detached.getByLabel('Paragraph to append').fill(text);
		await detached.getByRole('button', { name: 'Append paragraph to copy' }).click();
		await expect(chapter).toContainText(text);
		await expect(chapter.locator('em')).toHaveCount(0);
		await downloadChapterCopy(detached, 'Download detached copy', returnedPath);
	} finally {
		await detached.close();
	}
}

async function reviewReturnedCopy(page: Page, returnedPath: string): Promise<void> {
	await page.getByLabel('Choose returned share file').setInputFiles(returnedPath);
	await page.getByRole('button', { name: 'Review returned copy' }).click();
}

test('returns a detached share copy and applies it as one Undo action without replacing Chapter Six', async ({
	page,
}, testInfo) => {
	await startProject(page);
	const exportButton = page.getByRole('button', { name: 'Export Chapter Five share copy' });
	await page.locator('#project-combine').click();
	await expect(exportButton).toBeDisabled();
	await page.locator('#project-save').click();
	await expect(exportButton).toBeEnabled();
	const base = await snapshot(page);
	const exportedPath = testInfo.outputPath('exported.json');
	const returnedPath = testInfo.outputPath('returned.json');
	const paragraph = 'The ferry arrives at <em>first light</em>.';
	await downloadChapterCopy(page, 'Export Chapter Five share copy', exportedPath);
	await editDetachedCopy(page, exportedPath, returnedPath, paragraph);
	await expect(page.getByRole('region', { name: 'Detached Chapter Five' })).toHaveCount(0);
	expect(await snapshot(page)).toEqual(base);

	const destinationText = 'Chapter Six continues inland.';
	await page.locator('#project-second-chapter').fill(destinationText);
	await page.locator('#project-edit-second').click();
	const destination = await snapshot(page);
	await reviewReturnedCopy(page, returnedPath);
	const basePreview = page.getByRole('region', { name: 'Base (saved starting point)' });
	const currentPreview = page.getByRole('region', { name: 'Current project chapter' });
	const incomingPreview = page.getByRole('region', { name: 'Incoming share copy' });
	await expect(basePreview).toContainText('Check the harbor map.');
	await expect(currentPreview).toContainText('Check the harbor map.');
	await expect(incomingPreview).toContainText('Check the harbor map.');
	await expect(basePreview).not.toContainText(paragraph);
	await expect(currentPreview).not.toContainText(paragraph);
	await expect(incomingPreview).toContainText(paragraph);
	await expect(incomingPreview.locator('em')).toHaveCount(0);
	expect(await snapshot(page)).toEqual(destination);

	await page.getByRole('button', { name: 'Apply returned Chapter Five' }).click();
	await expect(page.locator('#project-share-status')).toContainText('Share copy applied.');
	const applied = await snapshot(page);
	expect(applied.authored).toContain(paragraph);
	expect(applied).toMatchObject({
		displayed: applied.authored,
		revision: destination.revision + 1,
		undo: destination.undo + 1,
		secondChapter: destinationText,
		notes: base.notes,
		stored: base.stored,
	});
	await page.locator('#project-undo').click();
	expect(await snapshot(page)).toMatchObject({
		point: destination.point,
		authored: destination.authored,
		secondChapter: destinationText,
		notes: base.notes,
	});
});

test('rechecks a ready share review and refuses a conflicting Chapter Five edit', async ({
	page,
}, testInfo) => {
	await startProject(page);
	await page.locator('#project-combine').click();
	await page.locator('#project-save').click();
	const exportedPath = testInfo.outputPath('exported.json');
	const returnedPath = testInfo.outputPath('returned.json');
	await downloadChapterCopy(page, 'Export Chapter Five share copy', exportedPath);
	await editDetachedCopy(page, exportedPath, returnedPath, 'A different ferry arrives.');
	await reviewReturnedCopy(page, returnedPath);
	const apply = page.getByRole('button', { name: 'Apply returned Chapter Five' });
	await expect(apply).toBeEnabled();

	await typeFixtureKey(page, 'Q');
	await expect.poll(async () => (await snapshot(page)).authored).toContain('Q');
	const edited = await snapshot(page);
	await apply.click();
	const status = page.locator('#project-share-status');
	await expect(status).toContainText('Could not apply share copy:');
	await expect(apply).toBeDisabled();
	expect(await snapshot(page)).toEqual(edited);

	await page.getByRole('button', { name: 'Review returned copy' }).click();
	await expect(status).toContainText('Chapter Five changed in both versions.');
	await expect(page.getByRole('region', { name: 'Current project chapter' })).toContainText('Q');
	await expect(apply).toBeDisabled();
	expect(await snapshot(page)).toEqual(edited);
});
