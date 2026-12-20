import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { PROSEMIRROR_FORMAT } from './protocol';
import type { Catalog, Item, SaveRequest } from './protocol';

type Disk = { catalog: Catalog; payloads: Record<string, readonly number[]> };
type Harness = {
	catalogReads: number;
	reads: string[];
	saves: SaveRequest[];
	loseNextReceipt: boolean;
	advanceDiskRevision: () => void;
};

declare global {
	interface Window {
		fixtureHarness: Harness;
	}
}

function installMock(format: string): void {
	function item(
		id: string,
		title: string,
		parentId: string | null,
		position: number,
		mime: string | null = null,
	): Item {
		return { id, title, parentId, position, format: mime, formatVersion: mime ? 1 : null };
	}

	function documentBytes(text: string, intro = false): number[] {
		const paragraph = { type: 'paragraph', content: [{ type: 'text', text }] };
		const chapter = [
			{
				type: 'paragraph',
				content: [{ type: 'text', text, marks: [{ type: 'strong' }, { type: 'em' }] }],
			},
			{ type: 'page_break' },
			{ type: 'paragraph', content: [{ type: 'text', text: 'After the break' }] },
		];
		const json = JSON.stringify({ type: 'doc', content: intro ? chapter : [paragraph] });
		return Array.from(new TextEncoder().encode(json));
	}

	const initial: Disk = {
		catalog: {
			revision: 1,
			items: [
				item('work-a', 'Work A', null, 0),
				item('work-b', 'Work B', null, 1),
				item('chapter', 'Chapter', 'work-a', 0, format),
				item('scene-1', 'Scene One', 'chapter', 0, format),
				item('scene-2', 'Scene Two', 'chapter', 1, format),
				item('map', 'Map', null, 2, 'image/png'),
				item('unknown', 'Unknown', null, 3, 'application/x-fixture'),
			],
			references: [
				{ sourceId: 'chapter', targetId: 'map' },
				{ sourceId: 'scene-1', targetId: 'map' },
			],
		},
		payloads: {
			chapter: documentBytes('Opening', true),
			'scene-1': documentBytes('First scene'),
			'scene-2': documentBytes('Second scene'),
			map: [1, 2, 3],
			unknown: [0, 255, 254, 0, 42],
		},
	};
	const storageKey = 'save-reopen-test-disk';
	const stored = sessionStorage.getItem(storageKey);
	let disk: Disk = stored ? JSON.parse(stored) : initial;
	let release: (() => void) | undefined;
	let writing = false;
	const harness: Harness = {
		catalogReads: 0,
		reads: [],
		saves: [],
		loseNextReceipt: false,
		advanceDiskRevision() {
			const catalog = { ...disk.catalog, revision: disk.catalog.revision + 100 };
			replaceDisk({ ...disk, catalog });
		},
	};
	window.fixtureHarness = harness;
	window.__TAURI__ = { core: { invoke } };

	async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
		switch (command) {
			case 'read_catalog':
				harness.catalogReads++;
				return structuredClone(disk.catalog) as T;
			case 'read_payload': {
				const id = String(args?.id);
				harness.reads.push(id);
				return { id, bytes: [...disk.payloads[id]] } as T;
			}
			case 'save_status':
				return { paused: release !== undefined } as T;
			case 'release_save':
				release?.();
				return undefined as T;
			case 'save_snapshot':
				return (await save(args)) as T;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	}

	function replaceDisk(next: Disk): void {
		disk = next;
		sessionStorage.setItem(storageKey, JSON.stringify(disk));
	}

	async function save(args?: Record<string, unknown>) {
		if (writing) {
			throw new Error('Concurrent saves');
		}
		writing = true;
		try {
			const request = structuredClone(args?.request) as SaveRequest;
			harness.saves.push(request);
			if (request.expectedRevision !== disk.catalog.revision) {
				throw new Error('stale save base');
			}
			if (args?.pause) {
				await new Promise<void>((resolve) => {
					release = resolve;
				});
			}
			if (args?.fail) {
				throw new Error('injected pre-commit failure');
			}
			const payloads = { ...disk.payloads };
			for (const { id, bytes } of request.payloads) {
				payloads[id] = bytes;
			}
			replaceDisk({ catalog: request.catalog, payloads });
			if (harness.loseNextReceipt) {
				harness.loseNextReceipt = false;
				throw new Error('injected missing receipt');
			}
			return { revision: request.catalog.revision, writeMs: 2 };
		} finally {
			writing = false;
			release = undefined;
		}
	}
}

function recordedSaves(page: Page): Promise<SaveRequest[]> {
	return page.evaluate(() => window.fixtureHarness.saves);
}

function payloadText(request: SaveRequest, id: string): string {
	const payload = request.payloads.find((entry) => entry.id === id);
	if (!payload) {
		throw new Error(`Missing saved payload: ${id}`);
	}
	return new TextDecoder().decode(Uint8Array.from(payload.bytes));
}

async function typeAtEnd(page: Page, text: string): Promise<void> {
	const editor = page.getByRole('textbox', { name: 'Document text' });
	const paragraph = editor.locator('p').last();
	await paragraph.click();
	await page.keyboard.press('End');
	await page.keyboard.type(text);
}

async function waitForPause(page: Page): Promise<void> {
	await expect
		.poll(async () => {
			await page.getByRole('button', { name: 'Check native status' }).click();
			return page.locator('#native-result').textContent();
		})
		.toBe('Native write paused.');
}

async function clickSave(page: Page): Promise<void> {
	await page.getByRole('button', { name: 'Save snapshot' }).click();
}

test.beforeEach(async ({ page }) => {
	await page.addInitScript(installMock, PROSEMIRROR_FORMAT);
	await page.goto('/');
	await expect(page.locator('#stored-revision')).toHaveText('1');
});

test('loads lazily, captures immutable snapshots, coalesces saves, and reopens authored content', async ({
	page,
}) => {
	const editor = page.getByRole('textbox', { name: 'Document text' });
	const status = page.locator('#save-result');
	await expect(page.getByRole('button', { name: 'Chapter', exact: true })).toBeVisible();
	const initialReads = await page.evaluate(() => ({
		catalogs: window.fixtureHarness.catalogReads,
		payloads: window.fixtureHarness.reads,
	}));
	expect(initialReads).toEqual({ catalogs: 1, payloads: [] });
	await page.getByRole('button', { name: 'Chapter', exact: true }).click();
	await expect(editor.locator('strong em')).toHaveText('Opening');
	await expect(editor.locator('hr')).toHaveCount(1);
	await typeAtEnd(page, ' first');
	await page.getByLabel('Pause next native write').check();
	await clickSave(page);
	await waitForPause(page);
	const [firstCapture] = await recordedSaves(page);
	expect(firstCapture.expectedRevision).toBe(1);
	expect(firstCapture.payloads.map(({ id }) => id)).toEqual(['chapter']);
	expect(payloadText(firstCapture, 'chapter')).toContain('After the break first');

	await typeAtEnd(page, ' later');
	await page.getByRole('button', { name: 'Move Scene One to Work B' }).click();
	await page.getByText('Shared references', { exact: true }).click();
	await expect(page.getByText('scene-1 → map')).toBeVisible();
	await page.getByRole('button', { name: 'Scene One', exact: true }).click();
	await expect(editor).toHaveText('First scene');
	await typeAtEnd(page, ' moved');
	await clickSave(page);
	await expect(status).toContainText('A save is queued.');
	await typeAtEnd(page, ' latest');
	await clickSave(page);
	await page.getByLabel('Pause next native write').check();
	await page.getByRole('button', { name: 'Read stored catalog' }).click();
	await expect(page.locator('#disk-catalog')).toContainText('"revision": 1');
	await page.getByRole('button', { name: 'Resume native write' }).click();
	await waitForPause(page);
	await expect(page.locator('#stored-revision')).toHaveText(String(firstCapture.catalog.revision));
	await page.getByRole('button', { name: 'Read stored catalog' }).click();
	const diskText = await page.locator('#disk-catalog').textContent();
	expect(JSON.parse(diskText ?? '')).toEqual(firstCapture.catalog);
	await page.getByRole('button', { name: 'Chapter', exact: true }).click();
	await expect(editor).toContainText('After the break first later');
	await page.getByRole('button', { name: 'Read selected payload from disk' }).click();
	await expect(page.locator('#disk-payload')).toContainText('After the break first"');

	const saves = await recordedSaves(page);
	expect(saves).toHaveLength(2);
	const second = saves[1];
	expect(second.expectedRevision).toBe(firstCapture.catalog.revision);
	expect(second.payloads.map(({ id }) => id)).toEqual(['chapter', 'scene-1']);
	expect(second.catalog.items.find(({ id }) => id === 'scene-1')?.parentId).toBe('work-b');
	expect(second.catalog.references).toEqual(firstCapture.catalog.references);
	expect(payloadText(second, 'scene-1')).toContain('First scene moved latest');
	await typeAtEnd(page, ' unsaved');
	const selectionBefore = await page.evaluate(() => window.getSelection()?.anchorOffset);
	await page
		.getByRole('button', { name: 'Resume native write' })
		.evaluate((button: HTMLButtonElement) => button.click());
	await expect(page.locator('#stored-revision')).toHaveText(String(second.catalog.revision));
	await expect(editor).toBeFocused();
	const selectionAfter = await page.evaluate(() => window.getSelection()?.anchorOffset);
	expect(selectionAfter).toBe(selectionBefore);
	await expect(editor).toContainText('unsaved');
	await expect(status).toContainText('Live changes are not all stored.');
	await expect(page.locator('#timings')).toContainText(
		/Preparation: .*Invoke round trip: .*Native write: 2.00 ms/,
	);
	const completed = await recordedSaves(page);
	expect(completed).toHaveLength(2);

	await page.reload();
	await expect(page.locator('#current-revision')).toHaveText(String(second.catalog.revision));
	await page.getByRole('button', { name: 'Chapter', exact: true }).click();
	await expect(editor).toContainText('After the break first later');
	await expect(editor).not.toContainText('unsaved');
	await expect(editor.locator('strong em')).toHaveText('Opening');
	await expect(editor.locator('hr')).toHaveCount(1);
	await page.getByRole('button', { name: 'Unknown', exact: true }).click();
	await expect(page.locator('#editor-status')).toContainText('Saving leaves its bytes unchanged');
	const reopenedReads = await page.evaluate(() => window.fixtureHarness.reads);
	expect(reopenedReads).toEqual(['chapter']);
	await page.getByRole('button', { name: 'Read selected payload from disk' }).click();
	await expect(page.locator('#disk-payload')).toHaveText('unknown: 5 bytes · 00 ff fe 00 2a');
});

test('keeps queued changes on failure and retries latest after a disk reread', async ({ page }) => {
	await page.getByRole('button', { name: 'Scene Two', exact: true }).click();
	await typeAtEnd(page, ' first');
	await page.getByLabel('Pause next native write').check();
	await page.getByLabel('Fail next native write').check();
	await clickSave(page);
	await waitForPause(page);
	await typeAtEnd(page, ' queued');
	await clickSave(page);
	await page.getByRole('button', { name: 'Resume native write' }).click();
	await expect(page.locator('#save-result')).toContainText(
		'Disk is still at revision 1. A save is queued.',
	);
	await expect(page.getByRole('textbox')).toContainText('Second scene first queued');
	const failed = await page.evaluate(() => ({
		reads: window.fixtureHarness.catalogReads,
		saves: window.fixtureHarness.saves.length,
	}));
	expect(failed).toEqual({ reads: 2, saves: 1 });
	const retry = page.getByRole('button', { name: 'Retry save' });
	await typeAtEnd(page, ' retry');
	await retry.click();
	await expect(page.locator('#save-result')).toHaveText(/^Saved revision \d+\.$/);
	const [, retried] = await recordedSaves(page);
	expect(retried.expectedRevision).toBe(1);
	expect(payloadText(retried, 'scene-2')).toContain('Second scene first queued retry');
});

test('recognizes a committed snapshot after losing its receipt without auto-saving the queue', async ({
	page,
}) => {
	await page.getByRole('button', { name: 'Scene One', exact: true }).click();
	await typeAtEnd(page, ' committed');
	await page.evaluate(() => {
		window.fixtureHarness.loseNextReceipt = true;
	});
	await page.getByLabel('Pause next native write').check();
	await clickSave(page);
	await waitForPause(page);
	await typeAtEnd(page, ' pending');
	await clickSave(page);
	await page.getByRole('button', { name: 'Resume native write' }).click();
	await expect(page.locator('#save-result')).toContainText(
		'the save receipt was missing or invalid. A save is queued.',
	);
	const captures = await recordedSaves(page);
	expect(captures).toHaveLength(1);
	const [first] = captures;
	await expect(page.locator('#stored-revision')).toHaveText(String(first.catalog.revision));
	await expect(page.getByRole('textbox')).toContainText('First scene committed pending');
	const reads = await page.evaluate(() => window.fixtureHarness.reads);
	expect(reads).toEqual(['scene-1', 'scene-1']);
	await page.getByRole('button', { name: 'Retry save' }).click();
	await expect(page.locator('#save-result')).toHaveText(/^Saved revision \d+\.$/);
	const [, next] = await recordedSaves(page);
	expect(next.expectedRevision).toBe(first.catalog.revision);
	expect(payloadText(next, 'scene-1')).toContain('First scene committed pending');
});

test('does not rebase unsaved edits over an unexpected stored revision', async ({ page }) => {
	await page.getByRole('button', { name: 'Scene One', exact: true }).click();
	await typeAtEnd(page, ' keep live');
	await page.evaluate(() => window.fixtureHarness.advanceDiskRevision());
	await clickSave(page);
	const status = page.locator('#save-result');
	await expect(status).toContainText('Disk verification failed');
	await page.getByRole('button', { name: 'Retry save' }).click();
	await expect(status).toContainText('Stored revision 101 does not match the attempted snapshot.');
	await expect(page.getByRole('textbox')).toContainText('First scene keep live');
	const saves = await recordedSaves(page);
	expect(saves).toHaveLength(1);
});
