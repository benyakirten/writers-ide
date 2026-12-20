import { expect, test, type Locator, type Page } from '@playwright/test';
import type {
	IncrementalBody,
	IncrementalCatalog,
	IncrementalReceipt,
	IncrementalRequest,
} from './incremental-protocol';

declare global {
	interface Window {
		invokeIncrementalTestBridge: NonNullable<Window['__TAURI__']>['core']['invoke'];
	}
}

const activeText = 'The lantern is lit.';
const historicalText = 'An earlier draft ends here.';
const groupedText = 'The ferry waits until dawn.';
const groupedNote = 'Check the new ferry departure time.';

type SavedPoint = {
	parent: number | null;
	chapter: IncrementalBody;
	note: IncrementalBody;
	sixParent: string;
};
type BridgeCall = { command: string; args: Record<string, unknown> };

function chapterBody(text: string, version: number): IncrementalBody {
	const paragraph = { type: 'paragraph', content: [{ type: 'text', text }] };
	return { version, text: JSON.stringify([paragraph]), readMs: 0 };
}

// Keep the fake disk in the test process so a page reload creates a fresh client only.
async function installBridge(page: Page): Promise<BridgeCall[]> {
	const calls: BridgeCall[] = [];
	const note = { version: 1, text: 'Check the old timetable.', readMs: 0 };
	const six = chapterBody('Chapter Six stays unchanged.', 1);
	const points = new Map<number, SavedPoint>([
		[1, { parent: null, chapter: chapterBody(historicalText, 1), note, sixParent: 'book-a' }],
		[2, { parent: 1, chapter: chapterBody(activeText, 2), note, sixParent: 'book-a' }],
	]);
	let savedPoint = 2;
	let revision = 2;
	let release: (() => void) | undefined;

	function readPoint(point: unknown): SavedPoint {
		const stored = typeof point === 'number' ? points.get(point) : undefined;
		if (!stored) {
			throw new Error(`Unknown history point: ${point}`);
		}
		return stored;
	}

	function catalog(point: number): IncrementalCatalog {
		const { parent, chapter, note, sixParent } = readPoint(point);
		return {
			revision,
			savedPoint,
			point,
			parent,
			readMs: 0,
			items: [
				{
					id: 'book-a',
					title: 'Book One',
					parentId: null,
					position: 0,
					kind: 'book',
					bodyVersion: null,
				},
				{
					id: 'book-b',
					title: 'Book Two',
					parentId: null,
					position: 1,
					kind: 'book',
					bodyVersion: null,
				},
				{
					id: 'chapter',
					title: 'Chapter Five',
					parentId: 'book-a',
					position: 0,
					kind: 'chapter',
					bodyVersion: chapter.version,
				},
				{
					id: 'chapter-6',
					title: 'Chapter Six',
					parentId: sixParent,
					position: 1,
					kind: 'chapter',
					bodyVersion: six.version,
				},
				{
					id: 'research-1',
					title: 'Research',
					parentId: 'book-a',
					position: 2,
					kind: 'note',
					bodyVersion: note.version,
				},
			],
		};
	}

	async function save(
		{ expectedRevision, expectedPoint, action }: IncrementalRequest,
		pause: unknown,
	): Promise<IncrementalReceipt> {
		if (release || expectedRevision !== revision || expectedPoint !== savedPoint) {
			throw new Error('Unexpected overlapping or stale save');
		}
		if (pause) {
			await new Promise<void>((resolve) => {
				release = resolve;
			});
		}
		let bodyWrites = 0;
		let placementWrites = 0;
		if (action.kind === 'select') {
			readPoint(action.point);
			savedPoint = action.point;
		} else {
			const previous = readPoint(savedPoint);
			const point = points.size + 1;
			points.set(point, {
				parent: savedPoint,
				chapter:
					action.chapter === undefined
						? previous.chapter
						: { version: point, text: action.chapter, readMs: 0 },
				note:
					action.note === undefined
						? previous.note
						: { version: point, text: action.note, readMs: 0 },
				sixParent: action.moveTo ?? previous.sixParent,
			});
			bodyWrites = Number(action.chapter !== undefined) + Number(action.note !== undefined);
			placementWrites = Number(action.moveTo !== undefined);
			savedPoint = point;
		}
		revision++;
		return {
			revision,
			point: savedPoint,
			parent: readPoint(savedPoint).parent,
			bodyWrites,
			placementWrites,
			writeMs: 0,
			commitMs: 0,
			pauseMs: 0,
			nativeMs: 0,
		};
	}

	async function invoke(command: string, args: Record<string, unknown> = {}) {
		calls.push({ command, args });
		switch (command) {
			case 'incremental_catalog': {
				const point = args.point === undefined ? savedPoint : (args.point as number);
				return catalog(point);
			}
			case 'incremental_body': {
				const stored = readPoint(args.point);
				switch (args.itemId) {
					case 'chapter':
						return stored.chapter;
					case 'chapter-6':
						return six;
					case 'research-1':
						return stored.note;
					default:
						throw new Error(`Unexpected body: ${args.itemId}`);
				}
			}
			case 'incremental_save':
				if (args.fail) {
					throw new Error('Unexpected failure injection');
				}
				return save(args.request as IncrementalRequest, args.pause);
			case 'incremental_status':
				return { paused: Boolean(release) };
			case 'incremental_release': {
				const resume = release;
				if (!resume) {
					throw new Error('No paused save to release');
				}
				release = undefined;
				resume();
				return;
			}
			default:
				throw new Error(`Unexpected fixture command: ${command}`);
		}
	}

	await page.exposeFunction('invokeIncrementalTestBridge', invoke);
	await page.addInitScript(() => {
		window.__WIDE_INCREMENTAL_SESSION__ = true;
		window.__TAURI__ = { core: { invoke: window.invokeIncrementalTestBridge } };
	});
	return calls;
}

function chapterReads(point: number, historical = false): BridgeCall[] {
	return [
		{ command: 'incremental_catalog', args: historical ? { point } : { point: undefined } },
		{ command: 'incremental_body', args: { point, itemId: 'chapter' } },
	];
}

function chapterEditor(page: Page): Locator {
	return page.getByRole('textbox', { name: 'Chapter Five', exact: true });
}

async function editorSelection(editor: Locator) {
	return editor.evaluate((element) => {
		const selection = window.getSelection();
		if (
			!selection ||
			!element.contains(selection.anchorNode) ||
			!element.contains(selection.focusNode)
		) {
			throw new Error('Expected a selection inside Chapter Five');
		}
		return {
			text: selection.toString(),
			anchor: selection.anchorOffset,
			focus: selection.focusOffset,
		};
	});
}

test('startup and preview request only the selected Chapter Five body', async ({ page }) => {
	const calls = await installBridge(page);
	await page.goto('/');
	const editor = chapterEditor(page);
	await expect(editor).toHaveText(activeText);
	await expect(page.getByText('Note body not loaded.', { exact: false })).toBeVisible();
	const state = page.getByText('Working revision 0 (based on point 2, parent 1).', {
		exact: false,
	});
	await expect(state).toContainText('No pending edits.');
	expect(calls).toStrictEqual(chapterReads(2));

	await page.getByRole('button', { name: 'Preview Chapter Five at point 1' }).click();
	await expect(page.getByRole('heading', { name: 'Chapter Five at point 1' })).toBeVisible();
	await expect(page.getByText(historicalText, { exact: true })).toBeVisible();
	await expect(editor).toHaveText(activeText);
	await expect(state).toContainText('No pending edits.');
	expect(calls.slice(2)).toStrictEqual(chapterReads(1, true));
});

test('the outline load benchmark reports both selective reads and real DOM updates', async ({
	page,
}) => {
	const calls: BridgeCall[] = [];
	const activeEnding = 'After the explicit page break.';
	const oldEnding = 'An earlier draft ends here, after the explicit page break.';
	function loadCatalog(point: number): IncrementalCatalog {
		const books = ['book-a', 'book-b'];
		const items: IncrementalCatalog['items'][number][] = books.map((id, position) => ({
			id,
			title: id,
			kind: 'book',
			parentId: null,
			position,
			bodyVersion: null,
		}));
		for (let index = 0; index < 2075; index++) {
			const id = ['chapter', 'chapter-6'][index] ?? `chapter-${index + 7}`;
			items.push({
				id,
				title: id,
				kind: 'chapter',
				parentId: 'book-a',
				position: index,
				bodyVersion: point === 61 ? 44 : 1,
			});
		}
		return {
			point,
			savedPoint: 61,
			revision: 61,
			parent: point === 61 ? 60 : null,
			items,
			readMs: 0.25,
		};
	}

	function loadBody(point: number): IncrementalBody {
		const active = point === 61;
		const note = {
			type: 'text',
			text: 'Research note',
			marks: [{ type: 'link', attrs: { href: '#research-1' } }],
		};
		const prose = {
			type: 'text',
			text: `${'The ferry waits. '.repeat(550)}${active ? activeEnding : oldEnding}`,
		};
		return {
			version: active ? 44 : 1,
			text: JSON.stringify([{ type: 'paragraph', content: [note, prose] }]),
			readMs: 0.5,
		};
	}

	await page.exposeFunction(
		'invokeIncrementalTestBridge',
		(command: string, args: Record<string, unknown>) => {
			calls.push({ command, args });
			switch (command) {
				case 'incremental_catalog':
					return loadCatalog(Number(args.point ?? 61));
				case 'incremental_body':
					return loadBody(Number(args.point));
				case 'finish_smoke':
					return;
				default:
					throw new Error(`Unexpected load benchmark command: ${command}`);
			}
		},
	);
	await page.addInitScript(() => {
		window.__WIDE_INCREMENTAL_SESSION__ = true;
		window.__WIDE_INCREMENTAL_LOAD_BENCHMARK__ = 'outline';
		window.__WIDE_FIXTURE_SMOKE__ = true;
		window.__TAURI__ = { core: { invoke: window.invokeIncrementalTestBridge } };
	});
	await page.goto('/');
	await expect.poll(() => calls.length).toBe(5);
	expect(calls.slice(0, 4)).toStrictEqual([...chapterReads(61), ...chapterReads(1, true)]);
	const [finish] = calls.slice(4);
	expect(finish).toMatchObject({ command: 'finish_smoke', args: { error: null } });
	const report = JSON.parse(String(finish.args.measurements));
	const decodeMs = {
		total: expect.any(Number),
		parse: expect.any(Number),
		authored: expect.any(Number),
		projection: expect.any(Number),
	};
	expect(report).toMatchObject({
		profile: 'outline',
		startup: {
			catalog: { point: 61, items: 2077, readMs: 0.25, invokeMs: expect.any(Number) },
			body: { point: 61, readMs: 0.5, invokeMs: expect.any(Number) },
			decodeMs,
			outlineRows: 2077,
			editorStateMs: expect.any(Number),
			editorViewMountMs: expect.any(Number),
			outlineDomFlushInclusiveMs: expect.any(Number),
		},
		preview: {
			catalog: { point: 1, items: 2077, readMs: 0.25, invokeMs: expect.any(Number) },
			body: { point: 1, readMs: 0.5, invokeMs: expect.any(Number) },
			decodeMs,
			previewTextAndDomFlushInclusiveMs: expect.any(Number),
		},
	});
	await expect(chapterEditor(page)).toContainText(activeEnding);
	await expect(page.getByRole('heading', { name: 'Chapter Five at point 1' })).toBeVisible();
});

test('a paused grouped save leaves later keyboard edits, selection and focus in the live editor', async ({
	page,
}) => {
	const calls = await installBridge(page);
	await page.goto('/');
	const editor = chapterEditor(page);
	const save = page.getByRole('button', { name: 'Save', exact: true });
	const disk = page.getByRole('region', { name: 'Read-only inspection' }).locator('pre[aria-live]');

	await page
		.getByRole('button', { name: 'Stage both edits and move Chapter Six to Book Two' })
		.click();
	await expect(editor.getByText(groupedText, { exact: true })).toBeVisible();
	await expect(page.getByText('Chapter Six is in book-b.', { exact: false })).toContainText(
		'Note edited in this session.',
	);
	await page.getByRole('checkbox', { name: 'Pause next native write' }).check();
	await save.click();
	await page.getByRole('button', { name: 'Check native pause' }).click();
	await expect(page.getByText('Native write paused before commit.')).toBeVisible();
	expect(calls[2]).toMatchObject({
		command: 'incremental_save',
		args: {
			pause: true,
			fail: false,
			request: {
				expectedRevision: 2,
				expectedPoint: 2,
				action: { kind: 'append', note: groupedNote, moveTo: 'book-b' },
			},
		},
	});

	await page.getByRole('button', { name: 'Read disk Chapter Five' }).click();
	await expect(disk).toContainText(
		`Disk point 2, chapter body version 2 (0.00 ms)\n${activeText}`,
		{ useInnerText: true },
	);
	await expect(disk).not.toContainText(groupedText);

	await editor.getByText(activeText, { exact: true }).click();
	await page.keyboard.press('Z');
	await expect(editor).toContainText('Z');
	await expect(
		page.getByText('Working revision 2 (based on point 2, parent 1).', { exact: false }),
	).toBeVisible();
	await page.keyboard.press('Shift+ArrowLeft');
	const selection = await editorSelection(editor);
	expect(selection.text).toBe('Z');
	const draft = await editor.textContent();
	await expect(editor).toBeFocused();

	// A pointer click on the release button would take focus from the editor.
	const release = page.getByRole('button', { name: 'Release native write' });
	await release.evaluate((button: HTMLButtonElement) => button.click());
	await expect(
		page.getByText('Captured revision saved. Newer edits still need Save.'),
	).toBeVisible();
	await expect(
		page.getByText('Disk revision 3, point 3 (saved working revision 1).', { exact: false }),
	).toContainText('Unsaved changes.');
	await expect(save).toBeEnabled();
	await expect(editor).toBeFocused();
	expect(await editorSelection(editor)).toEqual(selection);
	expect(await editor.textContent()).toBe(draft);

	await page.getByRole('button', { name: 'Read disk Chapter Five' }).click();
	await expect(disk).toHaveText(
		`Disk point 3, chapter body version 3 (0.00 ms)\n${activeText}\n${groupedText}`,
	);
	await page.getByRole('button', { name: 'Read disk note' }).click();
	await expect(disk).toHaveText(
		`Disk point 3, research-1 body version 3 (0.00 ms)\n${groupedNote}`,
	);
});

test('fresh reopen can undo the saved group with a pointer-only save', async ({ page }) => {
	const calls = await installBridge(page);
	await page.goto('/');
	const editor = chapterEditor(page);
	const save = page.getByRole('button', { name: 'Save', exact: true });
	const reopen = page.getByRole('button', { name: 'Reopen fresh editor' });

	await page
		.getByRole('button', { name: 'Stage both edits and move Chapter Six to Book Two' })
		.click();
	await save.click();
	await expect(page.getByText('Saved.', { exact: true })).toBeVisible();

	const reopenStart = calls.length;
	const navigation = page.waitForEvent('framenavigated');
	await reopen.click();
	await navigation;
	await expect(editor.getByText(groupedText, { exact: true })).toBeVisible();
	await expect(page.getByText('Chapter Six is in book-b.', { exact: false })).toContainText(
		'Note body not loaded.',
	);
	expect(calls.slice(reopenStart)).toStrictEqual(chapterReads(3));

	const undoStart = calls.length;
	await page.getByRole('button', { name: 'Undo', exact: true }).click();
	await expect(editor).toHaveText(activeText);
	await expect(page.getByText('Chapter Six is in book-a.', { exact: false })).toBeVisible();
	await expect(
		page.getByText('Disk revision 3, point 3 (saved working revision 0).', { exact: false }),
	).toContainText('Unsaved changes.');
	expect(calls.slice(undoStart)).toStrictEqual(chapterReads(2, true));

	const saveStart = calls.length;
	await save.click();
	await expect(
		page.getByText('Disk revision 4, point 2 (saved working revision 1).', { exact: false }),
	).toContainText('No pending edits.');
	expect(calls.slice(saveStart)).toStrictEqual([
		{
			command: 'incremental_save',
			args: {
				pause: false,
				fail: false,
				request: { expectedRevision: 3, expectedPoint: 3, action: { kind: 'select', point: 2 } },
			},
		},
	]);
});
