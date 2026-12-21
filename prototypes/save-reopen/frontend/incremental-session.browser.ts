import { expect, test, type Locator, type Page } from '@playwright/test';
import writingChapter from '../../../e2e/fixtures/word-processing/authored-preview-chapter.json' with { type: 'json' };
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
async function installBridge(page: Page, writingPreview = false): Promise<BridgeCall[]> {
	const calls: BridgeCall[] = [];
	const note = { version: 1, text: 'Check the old timetable.', readMs: 0 };
	const six = chapterBody('Chapter Six stays unchanged.', 1);
	const activeChapter = writingPreview
		? { version: 2, readMs: 0, text: JSON.stringify(writingChapter.content) }
		: chapterBody(activeText, 2);
	const points = new Map<number, SavedPoint>([
		[1, { parent: null, chapter: chapterBody(historicalText, 1), note, sixParent: 'book-a' }],
		[2, { parent: 1, chapter: activeChapter, note, sixParent: 'book-a' }],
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
	await page.addInitScript((preview) => {
		window.__WIDE_INCREMENTAL_SESSION__ = true;
		window.__WIDE_INCREMENTAL_WRITING_PREVIEW__ = preview;
		window.__TAURI__ = { core: { invoke: window.invokeIncrementalTestBridge } };
	}, writingPreview);
	return calls;
}

function chapterReads(point: number, historical = false, raw = false): BridgeCall[] {
	return [
		{ command: 'incremental_catalog', args: historical ? { point } : { point: undefined } },
		{
			command: raw ? 'incremental_load_body_raw' : 'incremental_body',
			args: { point, itemId: 'chapter' },
		},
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

function expectedWritingBlocks(prefix: string) {
	const [heading, quote, ...rest] = writingChapter.content;
	const paragraph = quote.content?.[0];
	if (!paragraph || !('attrs' in paragraph)) {
		throw new Error('Missing authored quote paragraph attributes');
	}
	return [
		{ ...heading, content: [{ type: 'text', text: `${prefix}Harbor approach` }] },
		{ ...quote, content: [{ ...paragraph, attrs: { ...paragraph.attrs, peer: false } }] },
		...rest,
	];
}

async function typeAtHeadingStart(page: Page, editor: Locator, text: string): Promise<void> {
	const heading = editor.locator('h2');
	await heading.click();
	await heading.evaluate((element) => {
		window.getSelection()?.collapse(element.firstChild, 0);
	});
	await page.keyboard.type(text);
}

test('writing page preview reflows during save and reopens the accepted chapter history', async ({
	page,
}) => {
	const calls = await installBridge(page, true);
	await page.goto('/');
	const editor = chapterEditor(page);
	const preview = page.getByRole('region', { name: 'Writing page preview' });
	const heading = preview.locator('h2').filter({ hasText: 'Harbor approach' });
	const pages = preview.locator('.prosemirror-page');
	const save = page.getByRole('button', { name: 'Save', exact: true });
	await expect(heading).toHaveText('Harbor approach');
	await expect(preview.locator('.ProseMirror')).toHaveAttribute('contenteditable', 'false');
	const wide = await pages.count();
	await preview.getByRole('button', { name: 'Narrow page preview' }).click();
	await expect.poll(() => pages.count()).toBeGreaterThan(wide);
	await expect(save).toBeDisabled();
	expect(calls).toStrictEqual(chapterReads(2));

	await typeAtHeadingStart(page, editor, 'A');
	await expect(heading).toHaveText('AHarbor approach');
	await page.getByLabel('Pause next native write').check();
	await save.click();
	await page.getByRole('button', { name: 'Check native pause' }).click();
	await expect(page.getByText('Native write paused before commit.')).toBeVisible();
	await preview.getByRole('button', { name: 'Wide page preview' }).click();
	await expect(pages).toHaveCount(wide);
	await typeAtHeadingStart(page, editor, 'B');
	await expect(heading).toHaveText('BAHarbor approach');
	const readDisk = page.getByRole('button', { name: 'Read disk Chapter Five' });
	const disk = page.getByRole('region', { name: 'Read-only inspection' }).locator('pre[aria-live]');
	await readDisk.click();
	await expect(disk).toContainText('Disk point 2');
	await expect(disk).not.toContainText('AHarbor approach');

	await page.getByRole('button', { name: 'Release native write' }).click();
	await expect(
		page.getByText('Captured revision saved. Newer edits still need Save.'),
	).toBeVisible();
	await readDisk.click();
	await expect(disk).toContainText('AHarbor approach');
	await expect(disk).not.toContainText('BAHarbor approach');
	await expect(editor.locator('h2')).toHaveText('BAHarbor approach');
	await expect(heading).toHaveText('BAHarbor approach');

	await save.click();
	const reopen = page.getByRole('button', { name: 'Reopen fresh editor' });
	await expect(reopen).toBeEnabled();
	const writes = calls.filter((call) => call.command === 'incremental_save');
	expect(writes).toHaveLength(2);
	for (const [index, prefix] of ['A', 'BA'].entries()) {
		const request = writes[index].args.request as IncrementalRequest;
		const action = request.action;
		expect(action).toEqual({ kind: 'append', chapter: expect.any(String) });
		if (action.kind !== 'append' || action.chapter === undefined) {
			throw new Error('Expected a chapter-only append');
		}
		expect(JSON.parse(action.chapter)).toEqual(expectedWritingBlocks(prefix));
	}

	await Promise.all([
		page.waitForEvent('framenavigated', { predicate: (frame) => frame === page.mainFrame() }),
		reopen.click(),
	]);
	await expect(editor.locator('h2')).toHaveText('BAHarbor approach');
	await expect(heading).toHaveText('BAHarbor approach');
	await expect(preview.getByRole('img', { name: 'Harbor chart' })).toHaveAttribute(
		'title',
		'North inlet',
	);
	await expect(preview.locator('.prosemirror-page-end')).toHaveCount(1);
	await page.getByRole('button', { name: 'Undo', exact: true }).click();
	await expect(editor.locator('h2')).toHaveText('AHarbor approach');
	await expect(heading).toHaveText('AHarbor approach');
	await readDisk.click();
	await expect(disk).toContainText('BAHarbor approach');
});

const activeEnding = 'After the explicit page break.';
const oldEnding = 'An earlier draft ends here, after the explicit page break.';
const rawFaults = [
	['typed-array', 'Expected an ArrayBuffer', 2],
	['truncated-header', 'Truncated raw Chapter Five body header', 2],
	['empty-tail', 'Invalid raw Chapter Five body length', 2],
	['oversized-tail', 'Invalid raw Chapter Five body length', 2],
	['wrong-point', 'did not echo the requested point', 2],
	['unsafe-version', 'Invalid raw Chapter Five body version ID', 2],
	['invalid-read-time', 'Invalid raw Chapter Five body read time', 2],
	['invalid-utf8', 'Raw Chapter Five body is not valid UTF-8', 2],
	['wrong-version', 'did not match its catalog version', 4],
	['different-old-text', 'did not match the JSON oracle at point 1', 6],
] as const;
type RawFault = (typeof rawFaults)[number][0];

async function installLoadBenchmarkBridge(page: Page, raw = false, fault?: RawFault) {
	const calls: BridgeCall[] = [];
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
			text: `Élan 🌊 e\u0301. ${'The ferry waits. '.repeat(550)}${active ? activeEnding : oldEnding}`,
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
				case 'incremental_load_body_raw':
				case 'incremental_body':
					return loadBody(Number(args.point));
				case 'finish_smoke':
					return;
				default:
					throw new Error(`Unexpected load benchmark command: ${command}`);
			}
		},
	);
	await page.addInitScript(
		({ raw, fault, activeEnding, oldEnding }) => {
			window.__WIDE_INCREMENTAL_SESSION__ = true;
			window.__WIDE_INCREMENTAL_LOAD_BENCHMARK__ = 'outline';
			window.__WIDE_INCREMENTAL_LOAD_RAW__ = raw;
			window.__WIDE_FIXTURE_SMOKE__ = true;
			window.__TAURI__ = { core: { invoke } };

			async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
				if (raw && command === 'incremental_body') {
					const editor = document.querySelector('.ProseMirror');
					const preview = document.querySelector(
						'section[aria-label="Read-only inspection"] pre:not([aria-live])',
					);
					if (
						!editor?.textContent?.endsWith(activeEnding) ||
						!preview?.textContent?.endsWith(oldEnding)
					) {
						throw new Error('The JSON oracle ran before both DOM updates.');
					}
				}
				const result = await window.invokeIncrementalTestBridge<unknown>(command, args);
				if (command !== 'incremental_load_body_raw') {
					return result as T;
				}
				return rawResponse(Number(args?.point), result as IncrementalBody) as T;
			}

			function rawResponse(point: number, { text, version, readMs }: IncrementalBody) {
				const isOld = point === 1;
				const value = isOld && fault === 'different-old-text' ? text.replace('É', 'È') : text;
				const bytes = new TextEncoder().encode(value);
				const buffer = new ArrayBuffer(24 + bytes.length);
				const header = new DataView(buffer);
				header.setBigUint64(0, BigInt(fault === 'wrong-point' ? point + 1 : point), true);
				const versionId =
					fault === 'unsafe-version'
						? 2n ** 53n
						: BigInt(isOld && fault === 'wrong-version' ? version + 1 : version);
				header.setBigUint64(8, versionId, true);
				header.setFloat64(16, fault === 'invalid-read-time' ? NaN : readMs, true);
				if (fault === 'invalid-utf8') {
					bytes[0] = 0xff;
				}
				new Uint8Array(buffer, 24).set(bytes);
				switch (fault) {
					case 'typed-array':
						return new Uint8Array(buffer);
					case 'truncated-header':
						return buffer.slice(0, 23);
					case 'empty-tail':
						return buffer.slice(0, 24);
					case 'oversized-tail':
						return new ArrayBuffer(24 + 4 * 1024 * 1024 + 1);
					default:
						return buffer;
				}
			}
		},
		{ raw, fault, activeEnding, oldEnding },
	);
	return calls;
}

test('the outline load benchmark reports both selective reads and real DOM updates', async ({
	page,
}) => {
	const calls = await installLoadBenchmarkBridge(page);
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
		transport: 'json',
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
	for (const { body } of [report.startup, report.preview]) {
		expect(body).not.toHaveProperty('receiveMs');
		expect(body).not.toHaveProperty('unpackMs');
	}
	await expect(chapterEditor(page)).toContainText(activeEnding);
	await expect(page.getByRole('heading', { name: 'Chapter Five at point 1' })).toBeVisible();
});

const measuredRawReads = [...chapterReads(61, false, true), ...chapterReads(1, true, true)];
const oracleReads = [chapterReads(61)[1], chapterReads(1)[1]];

test('raw load mounts and previews Chapter Five before calling the JSON oracle', async ({
	page,
}) => {
	const calls = await installLoadBenchmarkBridge(page, true);
	await page.goto('/');
	await expect.poll(() => calls.length).toBe(7);
	expect(calls.slice(0, -1)).toStrictEqual([...measuredRawReads, ...oracleReads]);
	const finish = calls.at(-1)!;
	expect(finish).toMatchObject({ command: 'finish_smoke', args: { error: null } });
	const report = JSON.parse(String(finish.args.measurements));
	expect(report).toMatchObject({
		profile: 'outline',
		transport: 'raw',
		startup: { body: { point: 61, version: 44, readMs: 0.5 } },
		preview: { body: { point: 1, version: 1, readMs: 0.5 } },
	});
	for (const { body } of [report.startup, report.preview]) {
		expect(body.receiveMs).toBeGreaterThanOrEqual(0);
		expect(body.unpackMs).toBeGreaterThanOrEqual(0);
		expect(body.invokeMs).toBeGreaterThanOrEqual(Math.max(body.receiveMs, body.unpackMs));
	}
	await expect(chapterEditor(page)).toContainText('Élan 🌊 e\u0301');
	await expect(chapterEditor(page)).toContainText(activeEnding);
	await expect(chapterEditor(page)).not.toContainText(oldEnding);
	await expect(page.getByText(oldEnding, { exact: false })).toBeVisible();
	await expect(
		page.getByText('Working revision 0 (based on point 61, parent 60).', { exact: false }),
	).toContainText('No pending edits.');
});

for (const [fault, message, readCount] of rawFaults) {
	test(`raw load rejects ${fault} without falling back to JSON`, async ({ page }) => {
		const calls = await installLoadBenchmarkBridge(page, true, fault);
		await page.goto('/');
		await expect.poll(() => calls.at(-1)?.command).toBe('finish_smoke');
		expect(calls.slice(0, -1)).toStrictEqual(
			[...measuredRawReads, ...oracleReads].slice(0, readCount),
		);
		const { args } = calls.at(-1)!;
		expect(args.measurements).toBeNull();
		expect(String(args.error)).toMatch(message);
		if (readCount === 2) {
			await expect(chapterEditor(page)).toHaveCount(0);
		} else {
			await expect(chapterEditor(page)).toContainText(activeEnding);
		}
	});
}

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
