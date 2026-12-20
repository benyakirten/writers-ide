import { expect, test, type Page } from '@playwright/test';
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

async function startProject(page: Page): Promise<Live> {
	await page.addInitScript((seed) => {
		window.__WIDE_PROJECT_SESSION__ = true;
		const chapter = JSON.stringify([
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
							if (args?.pause) {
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
	}, secondSeed);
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
