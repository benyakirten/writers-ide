import { expect, test, type Locator, type Page } from '@playwright/test';

const pasteHtml =
	'<p style="text-align:left"><strong>Harbor order</strong> stays.</p><p style="text-align:left"><em>Keep the map</em> nearby.</p>';

function chapterBody(place: string, tail: string): string {
	return JSON.stringify({
		type: 'doc',
		content: [
			{
				type: 'heading',
				attrs: { level: 2 },
				content: [
					{
						type: 'text',
						text: `The lantern swung above the empty ${place}. `.repeat(11).trimEnd(),
					},
				],
			},
			{ type: 'pageEnd' },
			{
				type: 'paragraph',
				content: [{ type: 'text', text: tail, marks: [{ type: 'italic' }] }],
			},
		],
	});
}

const sample = {
	title: 'First chapter',
	outline: [
		{ id: '1', title: 'Chapter 1' },
		{ id: '2', title: 'Chapter 2' },
	],
	documents: [
		chapterBody('road', 'After the explicit break.'),
		chapterBody('quay', 'Chapter two after the explicit break.'),
	],
};

async function installBranchingHistory(
	page: Page,
	snapshot = sample,
	branches?: { b: typeof sample; c: typeof sample },
) {
	await page.addInitScript(
		({ a, branches }) => {
			type Snapshot = typeof a;
			type Revision = { id: string; parent: string | null; snapshot: Snapshot };
			type Request = {
				kind: string;
				base?: string;
				target?: string;
				retiredChapterIds?: string[];
			} & Partial<Snapshot>;
			const initial: Revision = { id: 'aaaa1111', parent: null, snapshot: a };
			const revisions = new Map([[initial.id, initial]]);
			let current = initial;
			if (branches) {
				current = { id: 'bbbb2222', parent: initial.id, snapshot: branches.b };
				revisions.set(current.id, current);
				revisions.set('cccc3333', { id: 'cccc3333', parent: initial.id, snapshot: branches.c });
			}
			let saved = current;
			let closeCount = 0;
			function reply(revision: Revision) {
				return Promise.resolve({
					active: revision.id,
					saved: saved.id,
					nativeMs: 0,
					parent: revision.parent,
					snapshot: revision.snapshot,
					revisions: Array.from(revisions.values(), ({ id, parent, snapshot }) => ({
						id,
						parent,
						title: snapshot.title,
					})),
				});
			}
			function invoke(
				command: string,
				{ request = { kind: 'status' }, report }: { request?: Request; report?: unknown } = {},
			) {
				if (command === 'manuscript_benchmark_finish') {
					Reflect.set(window, 'trialBenchmarkReport', report);
					return Promise.resolve();
				}
				if (command === 'manuscript_history_close_copy') {
					revisions.clear();
					revisions.set(initial.id, initial);
					current = initial;
					saved = initial;
					closeCount++;
					Reflect.set(window, 'trialCloseCount', closeCount);
					return Promise.resolve();
				}
				if (
					command !== 'manuscript_history_trial' &&
					command !== 'manuscript_history_copy_project'
				) {
					throw new Error(`Unexpected command ${command}`);
				}
				if (request.kind !== 'status' && request.base !== current.id) {
					throw new Error('Stale trial operation');
				}
				switch (request.kind) {
					case 'status':
						break;
					case 'record': {
						const { title, outline, documents } = request;
						if (!title || !outline?.length || documents?.length !== outline.length) {
							throw new Error('Expected a complete project snapshot');
						}
						const editor = window.document.querySelector('.ProseMirror');
						Reflect.set(
							window,
							'trialRecordWasLocked',
							editor?.getAttribute('contenteditable') === 'false',
						);
						const id =
							revisions.size === 1
								? 'bbbb2222'
								: revisions.size === 2
									? 'cccc3333'
									: `new${revisions.size}`;
						current = { id, parent: current.id, snapshot: { title, outline, documents } };
						revisions.set(id, current);
						Reflect.set(window, 'recordedTrialSnapshot', current.snapshot);
						Reflect.set(window, 'recordedRetiredChapters', request.retiredChapterIds);
						break;
					}
					case 'undo':
						current = revisions.get(current.parent!)!;
						break;
					case 'inspectVisit':
						return reply(revisions.get(request.target!)!);
					case 'visit':
						current = revisions.get(request.target!)!;
						Reflect.set(window, 'trialLastVisit', current.id);
						if (Reflect.get(window, 'trialLoseVisitReply')) {
							Reflect.set(window, 'trialLoseVisitReply', false);
							return Promise.reject(new Error('Injected lost visit reply'));
						}
						break;
					case 'save':
						saved = current;
						break;
					case 'reopen':
						current = saved;
						break;
					default:
						throw new Error(`Unexpected operation ${request.kind}`);
				}
				return reply(current);
			}
			Reflect.set(window, '__TAURI_INTERNALS__', { invoke });
		},
		{ a: snapshot, branches },
	);
}

test('recorded project snapshots restore real edits to two chapters and the outline together', async ({
	page,
}) => {
	await installBranchingHistory(page);
	const title = page.getByRole('textbox', { name: 'Outline title' });
	const chapter = page.locator('.ProseMirror');
	const pointer = page.getByTestId('git-trial-current');
	const record = page.getByRole('button', { name: 'Record revision' });
	const save = page.getByRole('button', { name: 'Save revision' });
	const first = page.getByRole('button', { name: 'Chapter 1', exact: true });
	const second = page.getByRole('button', { name: 'Chapter 2', exact: true });
	const selectSplit = page.getByRole('button', { name: 'Select across marked boundary' });
	const revisions = page.getByRole('list', { name: 'Retained revisions' });
	await page.goto('/?case=git-history-trial');
	await expect(title).toHaveValue('First chapter');
	await expect(chapter.getByRole('heading')).not.toHaveCount(1);
	await selectSplit.click();
	const selected = await page.evaluate(() => window.getSelection()?.toString());
	expect(selected).toBeTruthy();
	await page.keyboard.insertText('X');
	await expect(chapter).toContainText('X');
	await second.click();
	await expect(chapter).not.toContainText('X');
	await selectSplit.click();
	await page.keyboard.insertText('Y');
	await expect(chapter).toContainText('Y');
	await first.click();
	await expect(chapter).toContainText('X');
	await title.fill('Outline B');
	await save.click();
	await expect(page.getByRole('alert')).toContainText('Record the current edits');
	await expect(pointer).toHaveText('Current: aaaa1111 · Saved: aaaa1111');
	await record.click();
	await expect(pointer).toHaveText('Current: bbbb2222 · Saved: aaaa1111');
	await page.getByRole('button', { name: 'Undo revision' }).click();
	await expect(title).toHaveValue('First chapter');
	await expect(chapter).not.toContainText('X');
	await second.click();
	await expect(chapter).not.toContainText('Y');
	await selectSplit.click();
	await page.keyboard.insertText('Z');
	await title.fill('Outline C');
	await record.click();
	await expect(pointer).toHaveText('Current: cccc3333 · Saved: aaaa1111');
	const alternatives = revisions.getByRole('list', {
		name: 'Continues from First chapter (aaaa1111)',
	});
	const branchB = alternatives.getByRole('button', { name: /Outline B/ });
	const branchC = alternatives.getByRole('button', { name: /Outline C/ });
	await expect(revisions.getByText('2 continuations')).toBeVisible();
	await expect(alternatives.locator(':scope > li')).toHaveCount(2);
	await expect(branchC).toHaveAttribute('aria-current', 'true');
	await expect(page.getByText('Recording now continues from Outline C (cccc3333).')).toBeVisible();
	await branchB.click();
	await expect(title).toHaveValue('Outline B');
	await expect(chapter).toContainText('Y');
	await first.click();
	await expect(chapter).toContainText('X');
	await save.click();
	await expect(pointer).toHaveText('Current: bbbb2222 · Saved: bbbb2222');
	await branchC.click();
	await expect(branchC).toHaveAttribute('aria-current', 'true');
	await expect(
		alternatives.locator('[data-revision="bbbb2222"]').getByText('Saved', { exact: true }),
	).toBeVisible();
	await expect(branchB).not.toHaveAttribute('aria-current');
	await expect(chapter).not.toContainText('X');
	await second.click();
	await expect(chapter).toContainText('Z');
	await page.getByRole('button', { name: 'Reopen saved revision' }).click();
	await expect(title).toHaveValue('Outline B');
	await expect(chapter).toContainText('Y');
	await expect(chapter.locator('em')).toHaveText('Chapter two after the explicit break.');
	await first.click();
	await expect(chapter).toContainText('X');
	await expect(chapter.locator('em')).toHaveText('After the explicit break.');
	await expect(revisions.getByRole('button')).toHaveCount(3);
	await expect(alternatives.locator(':scope > li')).toHaveCount(2);
	await expect(branchB).toHaveAttribute('aria-current', 'true');
	await revisions.getByRole('button', { name: /First chapter/ }).click();
	await expect(title).toHaveValue('First chapter');
	await revisions.getByRole('button', { name: /Outline C/ }).click();
	await expect(title).toHaveValue('Outline C');
	await expect(pointer).toHaveText('Current: cccc3333 · Saved: bbbb2222');
});

test('workspace cross-page rich-text paste records and reopens exact authored content', async ({
	page,
}) => {
	const first =
		'First paragraph. ' + 'The lantern swung above the empty road. '.repeat(11).trimEnd();
	const second = 'Second paragraph. The ferry returned.';
	const paragraph = (text: string) => ({ type: 'paragraph', content: [{ type: 'text', text }] });
	const original = {
		type: 'doc',
		content: [
			paragraph(first),
			paragraph(second),
			{ type: 'pageEnd' },
			paragraph('After the explicit break.'),
		],
	};
	const source = {
		title: 'Paste project',
		outline: [sample.outline[0]],
		documents: [JSON.stringify(original)],
	};
	await page.addInitScript((source) => {
		let active = 'original';
		let saved = active;
		const snapshots = new Map([[active, source]]);
		type Request = { kind: string; base: string; target?: string } & typeof source;
		function invoke(command: string, args?: { request: Request }) {
			const request = args?.request;
			if (command === 'manuscript_history_trial' && request?.base === active) {
				switch (request.kind) {
					case 'record': {
						const { title, outline, documents } = request;
						active = 'paste';
						snapshots.set(active, { title, outline, documents });
						Reflect.set(window, 'recordedPaste', JSON.parse(documents[0]));
						break;
					}
					case 'undo':
						active = 'original';
						break;
					case 'visit':
						active = request.target!;
						break;
					case 'save':
						saved = active;
						break;
					case 'reopen':
						active = saved;
						break;
					default:
						throw new Error('Unexpected history action');
				}
			} else if (command !== 'manuscript_history_copy_project') {
				throw new Error('Unexpected native command');
			}
			return Promise.resolve({
				active,
				saved,
				parent: active === 'original' ? null : 'original',
				snapshot: snapshots.get(active),
				revisions: Array.from(snapshots, ([id, { title }]) => ({
					id,
					title,
					parent: id === 'original' ? null : 'original',
				})),
			});
		}
		Reflect.set(window, '__TAURI_INTERNALS__', { invoke });
	}, source);
	await page.goto('/?case=git-history-workspace');
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	await expect(editor).toContainText('After the explicit break.');
	const range = await editor.evaluate((element) => {
		const paragraphs = [...element.querySelectorAll('p')];
		const start = paragraphs.find((entry) => entry.textContent?.startsWith('First paragraph.'));
		const end = paragraphs.find((entry) => entry.textContent?.startsWith('Second paragraph.'));
		if (
			!(element instanceof HTMLElement) ||
			!start?.firstChild ||
			!end?.firstChild ||
			start.parentElement === end.parentElement
		) {
			throw new Error('Expected paragraphs on different pages');
		}
		element.focus();
		window.getSelection()!.setBaseAndExtent(end.firstChild, 18, start.firstChild, 17);
		return window.getSelection()!.toString();
	});
	expect(range).toContain('Second paragraph.');
	await page.evaluate(
		() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
	);
	async function paste(html: string) {
		await editor.evaluate((element, markup) => {
			const data = new DataTransfer();
			data.setData('text/html', markup);
			element.dispatchEvent(
				new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }),
			);
		}, html);
	}
	const record = page.getByRole('button', { name: 'Record revision' });
	await paste('<p style="text-align:left">Only one paragraph</p>');
	await expect(page.getByRole('alert')).toContainText('two open paragraphs');
	await expect(editor).not.toContainText('Only one paragraph');
	await record.click();
	expect(await page.evaluate(() => Reflect.get(window, 'recordedPaste'))).toBeUndefined();
	await paste(pasteHtml);
	await expect(editor.locator('strong')).toHaveText('Harbor order');
	await expect(editor.locator('em')).toHaveText('Keep the map');
	await record.click();
	const captured = await page.evaluate(() => Reflect.get(window, 'recordedPaste'));
	const text = (value: string) => ({ type: 'text', text: value });
	expect(captured).toEqual({
		type: 'doc',
		content: [
			{
				type: 'paragraph',
				content: [
					text(first.slice(0, 17)),
					{ ...text('Harbor order'), marks: [{ type: 'bold' }] },
					text(' stays.'),
				],
			},
			{
				type: 'paragraph',
				content: [
					{ ...text('Keep the map'), marks: [{ type: 'italic' }] },
					text(' nearby.' + second.slice(18)),
				],
			},
			{ type: 'pageEnd' },
			paragraph('After the explicit break.'),
		],
	});
	await page.getByRole('button', { name: 'Undo revision' }).click();
	await expect(editor).not.toContainText('Harbor order');
	await expect(editor).toContainText('The ferry returned.');
	await page.getByRole('button', { name: /Paste project \(paste\)/ }).click();
	await page.getByRole('button', { name: 'Save revision' }).click();
	await page.getByRole('button', { name: /Paste project \(original\)/ }).click();
	await page.getByRole('button', { name: 'Reopen saved revision' }).click();
	await expect(editor.locator('strong')).toHaveText('Harbor order');
	await expect(editor.locator('em')).toHaveText('Keep the map');
	await expect(editor).toContainText('After the explicit break.');
});

test('the trial workspace shows the next short chapter and keeps the draft through docking', async ({
	page,
}) => {
	const paragraph = (text: string) => ({ type: 'paragraph', content: [{ type: 'text', text }] });
	const source = {
		...sample,
		documents: [
			JSON.stringify({ type: 'doc', content: [paragraph('Short opening chapter.')] }),
			JSON.stringify({
				type: 'doc',
				content: [
					paragraph('Second chapter starts here.'),
					{ type: 'pageEnd' },
					paragraph('After the explicit break.'),
				],
			}),
		],
	};
	await page.addInitScript((snapshot) => {
		function invoke(command: string) {
			if (command !== 'manuscript_history_copy_project') {
				throw new Error('Unexpected history write.');
			}
			return Promise.resolve({
				active: 'seed',
				saved: 'seed',
				parent: null,
				snapshot,
				revisions: [{ id: 'seed', parent: null, title: snapshot.title }],
			});
		}
		Reflect.set(window, '__TAURI_INTERNALS__', { invoke });
	}, source);
	await page.goto('/?case=git-history-workspace');
	const outline = page.getByRole('navigation', { name: 'Project outline' });
	await expect(outline.getByText('No project loaded')).toBeVisible();
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	const preview = page.getByLabel('Next chapter preview');
	await expect(editor).toContainText('Short opening chapter.');
	await expect(preview.getByText('Second chapter starts here.')).toBeInViewport();
	expect(
		await page.getByTestId('project-page-viewport').evaluate((element) => element.scrollTop),
	).toBe(0);
	await editor.getByText('Short opening chapter.').click();
	await page.keyboard.insertText('Keep this draft. ');
	await expect(editor).toContainText('Keep this draft.');
	await editor.evaluate((element) => Reflect.set(window, 'trialDockEditor', element));
	const top = page.locator('[data-dock="WINDOW_BLOCK_START"]');
	const right = page.locator('[data-dock="INLINE_END"]');
	const grip = top.getByRole('button', { name: 'Drag Basic Menu', exact: true });
	const box = (await grip.boundingBox())!;
	const start = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
	await page.mouse.move(start.x, start.y);
	await page.mouse.down();
	await page.mouse.move(start.x + 8, start.y + 8, { steps: 4 });
	await expect(page.locator('[data-dock-dragging="true"]')).toHaveCount(1);
	const target = (await right.locator('.dock-gap').last().boundingBox())!;
	await page.mouse.move(target.x + target.width / 2, target.y + target.height / 2, { steps: 20 });
	await page.mouse.up();
	await expect(right.getByRole('button', { name: 'Drag Basic Menu', exact: true })).toBeVisible();
	expect(
		await editor.evaluate((element) => element === Reflect.get(window, 'trialDockEditor')),
	).toBe(true);
	await expect(editor).toContainText('Keep this draft.');
	await editor.locator('p').click();
	await page.keyboard.press('ControlOrMeta+a');
	const bold = right.getByRole('button', { name: /add bold to text/i });
	await expect(bold).toBeEnabled();
	await bold.click({ delay: 100 });
	await expect(editor.locator('strong')).toContainText('Keep this draft.');
	await outline.getByRole('button', { name: 'Chapter 2' }).click({ delay: 100 });
	await expect(editor).toContainText('Second chapter starts here.');
	const pages = editor.locator('.prosemirror-page');
	await expect(pages).toHaveCount(2);
	await expect(pages.first()).toContainText('Second chapter starts here.');
	await expect(pages.first().locator('.prosemirror-page-end')).toHaveCount(1);
	await expect(pages.nth(1)).toContainText('After the explicit break.');
	await outline.getByRole('button', { name: 'Chapter 1' }).click();
	await expect(editor.locator('strong')).toContainText('Keep this draft.');
});

async function textPoint(locator: Locator, fraction: number) {
	return locator.evaluate((element, relativeX) => {
		const range = document.createRange();
		range.selectNodeContents(element);
		const bounds = range.getBoundingClientRect();
		return { x: bounds.left + bounds.width * relativeX, y: bounds.top + bounds.height / 2 };
	}, fraction);
}

test('one paginated draft edits both chapters and records their exact bodies together', async ({
	page,
}) => {
	const paragraph = (text: string) => ({ type: 'paragraph', content: [{ type: 'text', text }] });
	const tail = {
		type: 'paragraph',
		content: [{ type: 'text', text: 'After the explicit break.', marks: [{ type: 'italic' }] }],
	};
	const pageEnd = { type: 'pageEnd' };
	const body = (content: object[]) => JSON.stringify({ type: 'doc', content });
	await installBranchingHistory(page, {
		...sample,
		documents: [
			body([paragraph('Short opening.')]),
			body([paragraph('Second chapter.'), pageEnd, tail]),
		],
	});
	await page.goto('/?case=git-history-workspace&contiguous=1');
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	const pages = editor.locator('.prosemirror-page');
	const outline = page.getByRole('navigation', { name: 'Project outline' });
	await expect(editor).toHaveCount(1);
	await expect(editor.getByText('Second chapter.')).toBeInViewport();
	await expect(pages.first()).toContainText('Second chapter.');
	await expect(pages.first().locator('.prosemirror-page-end')).toHaveCount(1);
	await expect(pages.nth(1)).toContainText('After the explicit break.');
	await expect(page.getByLabel('Next chapter preview')).toHaveCount(0);

	const first = await textPoint(editor.getByText('Short opening.'), 0);
	const second = await textPoint(editor.getByText('Second chapter.'), 0.8);
	await page.mouse.move(first.x, first.y);
	await page.mouse.down();
	await page.mouse.move(second.x, second.y, { steps: 12 });
	await page.mouse.up();
	await expect
		.poll(() => page.evaluate(() => window.getSelection()?.toString()))
		.toMatch(/Short opening\.[\s\S]*Second/);

	const pageWidth = (await pages.first().boundingBox())?.width;
	await page.setViewportSize({ width: 1000, height: 720 });
	await expect(pages).toHaveCount(2);
	expect((await pages.first().boundingBox())?.width).toBe(pageWidth);

	const mounted = await editor.elementHandle();
	await outline.getByRole('button', { name: 'Chapter 2' }).click();
	await outline.getByRole('button', { name: 'Chapter 1' }).click();
	await page.keyboard.insertText('New ');
	await outline.getByRole('button', { name: 'Chapter 2' }).click();
	await page.keyboard.insertText('Changed ');
	await expect(editor).toContainText('New Short opening.');
	await expect(editor).toContainText('Changed Second chapter.');
	expect(await mounted?.evaluate((element) => element.isConnected)).toBe(true);

	await page.getByRole('button', { name: 'Record revision' }).click();
	await expect(page.getByTestId('git-trial-current')).toContainText('Current: bbbb2222');
	const snapshot = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
	expect(snapshot.outline).toEqual(sample.outline);
	expect(snapshot.documents.map((document: string) => JSON.parse(document))).toEqual([
		JSON.parse(body([paragraph('New Short opening.')])),
		JSON.parse(body([paragraph('Changed Second chapter.'), pageEnd, tail])),
	]);

	await page.getByRole('button', { name: 'Undo revision' }).click();
	await expect(editor).not.toContainText('New Short opening.');
	await expect(editor).not.toContainText('Changed Second chapter.');
	await page.getByRole('button', { name: /bbbb2222/ }).click();
	await expect(editor).toContainText('New Short opening.');
	await expect(editor).toContainText('Changed Second chapter.');
	await expect(pages.nth(1).locator('em')).toHaveText('After the explicit break.');
});

test('cooperative open locks the trial editor until all chapters are verified', async ({
	page,
}) => {
	await installBranchingHistory(page);
	await page.addInitScript(() => {
		const watch = new MutationObserver(() => {
			const editor = document.querySelector('.ProseMirror[contenteditable="false"]');
			if (!editor) {
				return;
			}
			watch.disconnect();
			const record = Array.from(document.querySelectorAll('button')).find(
				(button) => button.textContent?.trim() === 'Record revision',
			);
			Reflect.set(window, 'trialOpenWasLocked', record?.disabled);
			editor.dispatchEvent(
				new InputEvent('beforeinput', {
					inputType: 'insertText',
					data: 'must not edit during open',
					cancelable: true,
					bubbles: true,
				}),
			);
		});
		watch.observe(document, {
			subtree: true,
			childList: true,
			attributes: true,
			attributeFilter: ['contenteditable'],
		});
	});
	await page.goto('/?case=git-history-workspace&contiguous=1&scale=2&open=cooperative');
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	await expect(editor).toHaveAttribute('contenteditable', 'true');
	await expect(editor).not.toContainText('must not edit during open');
	await expect(editor).toContainText('Chapter two after the explicit break.');
	expect(await page.evaluate(() => Reflect.get(window, 'trialOpenWasLocked'))).toBe(true);
	await expect
		.poll(() => page.evaluate(() => Reflect.get(window, 'trialBenchmarkReport')))
		.toMatchObject({
			strategy: 'git-workspace-scale-cooperative-2',
			phases: [{ action: 'open', capReached: false, longestStepMs: expect.any(Number) }],
		});
});

test('cooperative open verifies a manuscript beyond the synchronous step limit', async ({
	page,
}, testInfo) => {
	const outline = Array.from({ length: 16 }, (_, index) => ({
		id: String(index + 1),
		title: `Chapter ${index + 1}`,
	}));
	const documents = outline.map(({ id }) =>
		chapterBody('quay', `After the break in chapter ${id}.`),
	);
	await installBranchingHistory(page, { ...sample, outline, documents });
	const path = '/?case=git-history-workspace&contiguous=1&scale=16';
	const report = () => page.evaluate(() => Reflect.get(window, 'trialBenchmarkReport'));
	await page.goto(path);
	await expect.poll(report).toMatchObject({ strategy: 'git-workspace-scale-16', cappedAt: 'open' });
	const synchronous = await report();

	await page.goto(`${path}&open=cooperative`);
	await expect.poll(report).toMatchObject({
		strategy: 'git-workspace-scale-cooperative-16',
		chapters: 16,
		phases: [{ action: 'open', capReached: false }],
	});
	const result = await report();
	await testInfo.attach('workspace-open-comparison', {
		body: JSON.stringify({ synchronous, cooperative: result }),
		contentType: 'application/json',
	});
	expect(result.phases[0].paginationSteps).toBeGreaterThan(40);
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	await expect(editor).toHaveAttribute('contenteditable', 'true');
	await expect(editor).toContainText('After the break in chapter 16.');
});

test('the continuous trial records and saves a verified split heading without reflow', async ({
	page,
}) => {
	const tail = 'After the explicit break in Chapter 1.';
	const documents = [chapterBody('road', tail), sample.documents[1]];
	await installBranchingHistory(page, { ...sample, documents });
	await page.goto('/?case=git-history-workspace&contiguous=1');
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	const paragraph = editor.getByText(tail, { exact: true });
	await expect(paragraph).toBeAttached();
	const original = await editor.elementHandle();
	await editor.focus();
	await paragraph.evaluate((element) => {
		const text = element.firstChild!.firstChild ?? element.firstChild!;
		window.getSelection()!.setBaseAndExtent(text, 0, text, 0);
	});
	await page.keyboard.insertText('B ');
	await expect(editor).toContainText(`B ${tail}`);
	await page.evaluate(() => {
		const measure = HTMLElement.prototype.getBoundingClientRect;
		HTMLElement.prototype.getBoundingClientRect = function () {
			if (this.matches('.ProseMirror h2')) {
				throw new Error('Record and Save must not measure manuscript headings.');
			}
			return measure.call(this);
		};
	});
	const pointer = page.getByTestId('git-trial-current');
	const save = page.getByRole('button', { name: 'Save revision', exact: true });
	await save.click();
	await expect(page.getByRole('alert')).toHaveText(
		'Record the current edits before saving or changing revisions.',
	);
	await expect(pointer).toHaveText('Current: aaaa1111 · Saved: aaaa1111');

	await page.getByRole('button', { name: 'Record revision' }).click();
	await expect(pointer).toHaveText('Current: bbbb2222 · Saved: aaaa1111');
	const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
	const expected = [documents[0].replace(tail, `B ${tail}`), documents[1]];
	expect(capture.outline).toEqual(sample.outline);
	expect(capture.documents.map((body: string) => JSON.parse(body))).toEqual(
		expected.map((body) => JSON.parse(body)),
	);
	await save.click();
	await expect(pointer).toHaveText('Current: bbbb2222 · Saved: bbbb2222');
	await expect(editor).toHaveAttribute('contenteditable', 'true');
	expect(await original?.evaluate((element) => element.isConnected)).toBe(true);
});

test('the continuous trial leaves unverified edits in place without recording them', async ({
	page,
}) => {
	await installBranchingHistory(page);
	await page.goto('/?case=git-history-workspace&contiguous=1');
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	await editor
		.getByText('After the explicit break.', { exact: true })
		.evaluate((paragraph) => paragraph.append(' UNVERIFIED'));
	await expect(editor).toContainText('UNVERIFIED');
	await page.evaluate(
		() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
	);
	await page.getByRole('button', { name: 'Record revision' }).click();
	await expect(page.getByRole('alert')).toContainText(
		'The draft was left in place and no revision was written.',
	);
	await expect(editor).toContainText('UNVERIFIED');
	await expect(page.getByTestId('git-trial-current')).toHaveText(
		'Current: aaaa1111 · Saved: aaaa1111',
	);
	expect(await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'))).toBeUndefined();
});

const recordCases = [
	{ name: 'writes the verified draft while the editor is locked' },
	{
		name: 'keeps the draft after an injected layout failure',
		inject: true,
		error: 'Injected Record measurement failure',
	},
	{
		name: 'records intact split headings across marked filler',
		split: true,
	},
];
for (const { name, inject, split, error } of recordCases) {
	test(`cooperative Record ${name}`, async ({ page }) => {
		const tail = 'After the explicit break in Chapter 1.';
		const longHeadings = [chapterBody('road', tail), sample.documents[1]];
		const documents = split
			? longHeadings
			: longHeadings.map((body, index) => {
					const chapter = JSON.parse(body);
					chapter.content[0].content[0].text = `Chapter ${index + 1}`;
					return JSON.stringify(chapter);
				});
		await installBranchingHistory(page, { ...sample, documents });
		if (inject) {
			await page.addInitScript(() => {
				const original = HTMLElement.prototype.getBoundingClientRect;
				let injected = false;
				HTMLElement.prototype.getBoundingClientRect = function () {
					const editor = this.closest('.ProseMirror[contenteditable="false"]');
					if (
						!injected &&
						this.matches('h2') &&
						this.textContent === 'Chapter 2' &&
						editor?.textContent?.includes('B After the explicit break in Chapter 1.')
					) {
						injected = true;
						throw new Error('Injected Record measurement failure');
					}
					return original.call(this);
				};
			});
		}
		await page.goto('/?case=git-history-workspace&contiguous=1&scale=2&record=cooperative');
		const report = () => page.evaluate(() => Reflect.get(window, 'trialBenchmarkReport'));
		await expect.poll(report).toMatchObject({
			strategy: 'git-workspace-scale-record-cooperative-2',
			phases: [{ action: 'open' }, { action: 'record' }],
			...(error && { error }),
		});
		const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
		await expect(editor).toHaveAttribute('contenteditable', 'true');
		await expect(editor).toContainText(`B ${tail}`);
		const pointer = page.getByTestId('git-trial-current');
		if (error) {
			await expect(pointer).toHaveText('Current: aaaa1111 · Saved: aaaa1111');
			const receipt = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
			expect(receipt).toBeUndefined();
		} else {
			expect(await report()).not.toHaveProperty('error');
			await expect(pointer).toHaveText('Current: bbbb2222 · Saved: aaaa1111');
			const locked = await page.evaluate(() => Reflect.get(window, 'trialRecordWasLocked'));
			expect(locked).toBe(true);
			const receipt = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
			const expected = [documents[0].replace(tail, `B ${tail}`), documents[1]];
			expect(receipt.documents.map((body: string) => JSON.parse(body))).toEqual(
				expected.map((body) => JSON.parse(body)),
			);
		}
	});
}

test('the continuous outline reveals offscreen chapters in the same editor', async ({ page }) => {
	await page.setViewportSize({ width: 1200, height: 540 });
	await installBranchingHistory(page);
	await page.goto('/?case=git-history-workspace&contiguous=1');
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	const viewport = page.getByTestId('project-page-viewport');
	const outline = page.getByRole('navigation', { name: 'Project outline' });
	const first = outline.getByRole('button', { name: 'Chapter 1' });
	const second = outline.getByRole('button', { name: 'Chapter 2' });
	const firstHeading = editor.getByRole('heading', { name: /empty road/ }).first();
	const secondHeading = editor.getByRole('heading', { name: /empty quay/ }).first();
	const mounted = await editor.elementHandle();
	await expect(secondHeading).not.toBeInViewport();

	await second.focus();
	await expect(second).toBeFocused();
	await page.keyboard.press('Enter');
	await expect(second).toHaveAttribute('aria-current', 'true');
	await expect(editor).toBeFocused();
	await expect(secondHeading).toBeInViewport();
	await expect(firstHeading).not.toBeInViewport();

	await first.click();
	await expect(first).toHaveAttribute('aria-current', 'true');
	await expect(editor).toBeFocused();
	await expect(firstHeading).toBeInViewport();
	expect(await viewport.evaluate((element) => element.scrollTop)).toBeLessThan(40);
	expect(await mounted?.evaluate((element) => element.isConnected)).toBe(true);
});

for (const action of [
	'replace',
	'replace across pages',
	'delete range',
	'Backspace',
	'Delete',
] as const) {
	test(`continuous history merges chapters with ${action} and restores both revisions`, async ({
		page,
	}) => {
		const paragraph = (text: string) => ({ type: 'paragraph', content: [{ type: 'text', text }] });
		const tail = {
			type: 'paragraph',
			content: [{ type: 'text', text: 'Keep this.', marks: [{ type: 'italic' }] }],
		};
		const pageEnd = { type: 'pageEnd' };
		const body = (content: object[]) => ({ type: 'doc', content });
		const acrossPages = action === 'replace across pages';
		const firstBlocks = acrossPages ? [paragraph('First.'), pageEnd] : [paragraph('First.')];
		const source = [body(firstBlocks), body([paragraph('Second.'), pageEnd, tail])];
		await installBranchingHistory(page, {
			...sample,
			documents: source.map((doc) => JSON.stringify(doc)),
		});
		await page.goto('/?case=git-history-workspace&contiguous=1');
		await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
		const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
		const outline = page.getByRole('navigation', { name: 'Project outline' });
		const divider = editor.locator('[data-trial-chapter-boundary]');
		await expect(divider).toHaveCount(1);
		const first = editor.getByText('First.', { exact: true });
		const second = editor.getByText('Second.', { exact: true });
		const pages = editor.locator('.prosemirror-page');
		await expect(pages).toHaveCount(acrossPages ? 3 : 2);
		await expect(pages.nth(acrossPages ? 1 : 0)).toContainText('Second.');
		let mergedBlocks: object[] = [paragraph('First.'), paragraph('Second.')];
		if (action === 'Backspace') {
			await outline.getByRole('button', { name: 'Chapter 2' }).click();
			await page.keyboard.press(action);
		} else if (action === 'Delete') {
			await outline.getByRole('button', { name: 'Chapter 1' }).click();
			for (let offset = 0; offset < 'First.'.length; offset++) {
				await page.keyboard.press('ArrowRight', { delay: 25 });
			}
			await expect
				.poll(() =>
					page.evaluate(() => {
						const selection = window.getSelection();
						return [selection?.anchorNode?.textContent, selection?.anchorOffset];
					}),
				)
				.toEqual(['First.', 'First.'.length]);
			await page.keyboard.press(action);
		} else {
			const start = await textPoint(first, 0);
			const end = await textPoint(second, 1);
			const afterSecond = { x: end.x + 3, y: end.y };
			const anchor = acrossPages ? afterSecond : start;
			const head = acrossPages ? start : afterSecond;
			await page.mouse.move(anchor.x, anchor.y);
			await page.mouse.down();
			await page.mouse.move(head.x, head.y, { steps: 12 });
			await page.mouse.up();
			await expect
				.poll(() => page.evaluate(() => window.getSelection()?.toString()))
				.toMatch(/First\.[\s\S]*Second\./);
			if (action === 'replace' || acrossPages) {
				await page.keyboard.insertText('Joined.');
				mergedBlocks = [paragraph('Joined.')];
			} else {
				await page.keyboard.press('Delete');
				mergedBlocks = [{ type: 'paragraph' }];
			}
		}
		await expect(divider).toHaveCount(0);
		await expect(outline.getByRole('button', { name: 'Chapter 2' })).toHaveCount(0);
		await expect(editor.locator('.prosemirror-page').nth(1).locator('em')).toHaveText('Keep this.');
		const save = page.getByRole('button', { name: 'Save revision' });
		await save.click();
		await expect(page.getByRole('alert')).toContainText('Record the current edits');
		await page.getByRole('button', { name: 'Record revision' }).click();
		const pointer = page.getByTestId('git-trial-current');
		await expect(pointer).toContainText('Current: bbbb2222');
		const snapshot = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
		expect(snapshot.outline).toEqual([sample.outline[0]]);
		expect(snapshot.documents.map((document: string) => JSON.parse(document))).toEqual([
			body([...mergedBlocks, pageEnd, tail]),
		]);
		expect(await page.evaluate(() => Reflect.get(window, 'recordedRetiredChapters'))).toEqual([
			'2',
		]);

		await save.click();
		await expect(pointer).toContainText('Saved: bbbb2222');
		await page.getByRole('button', { name: 'Undo revision' }).click();
		await expect(divider).toHaveCount(1);
		await expect(outline.getByRole('button', { name: 'Chapter 2' })).toBeVisible();
		await expect(first).toBeVisible();
		await expect(second).toBeVisible();
		await page.getByRole('button', { name: 'Reopen saved revision' }).click();
		await expect(divider).toHaveCount(0);
		await expect(outline.getByRole('button', { name: 'Chapter 2' })).toHaveCount(0);
		await expect(editor.locator('.prosemirror-page').nth(1).locator('em')).toHaveText('Keep this.');
	});
}

async function toggleTrialPlugin(page: Page, name: string, enabled: boolean): Promise<void> {
	const launcher = page.getByRole('button', { name: 'Plugins', exact: true });
	await launcher.click();
	const manager = page.getByRole('dialog', { name: 'Plugin manager', exact: true });
	const label = `${enabled ? 'Enable' : 'Disable'} ${name}`;
	await manager.getByRole('button', { name: label, exact: true }).click();
	const review = manager.getByRole('group', { name: 'Review plugin change', exact: true });
	await review.getByRole('button', { name: 'Confirm change', exact: true }).click();
	const article = manager.getByRole('article', { name, exact: true });
	await expect(article.getByRole('status')).toHaveText(enabled ? 'Active' : 'Inactive');
	await manager.getByRole('button', { name: 'Close plugin manager' }).click();
	await expect(manager).not.toBeVisible();
}

test('workspace Outline survives open and close, and its toggle preserves the editor and history', async ({
	page,
}) => {
	const paragraph = (text: string) =>
		JSON.stringify({
			type: 'doc',
			content: [{ type: 'paragraph', content: [{ type: 'text', text }] }],
		});
	await installBranchingHistory(page, {
		...sample,
		documents: [paragraph('First.'), paragraph('Second.')],
	});
	await page.goto('/?case=git-history-workspace&contiguous=1');
	const outline = page.getByRole('navigation', { name: 'Project outline' });
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	const pointer = page.getByTestId('git-trial-current');
	async function openProjectMenu() {
		await outline.getByRole('button', { name: 'Project', exact: true }).click();
		return page.getByRole('menu', { name: 'Project', exact: true });
	}
	await expect(outline.getByText('No project loaded')).toBeVisible();
	const initialSidebar = await outline.elementHandle();
	const emptyMenu = await openProjectMenu();
	await expect(emptyMenu.getByRole('menuitem', { name: 'Close Project' })).toBeDisabled();
	await emptyMenu.getByRole('menuitem', { name: 'Open Project…' }).click();
	await expect(editor).toContainText('First.');
	expect(await initialSidebar?.evaluate((element) => element.isConnected)).toBe(true);
	const mounted = await editor.elementHandle();
	await outline.getByRole('button', { name: 'Chapter 2' }).click();
	await page.keyboard.insertText('Recorded ');
	await page.getByRole('button', { name: 'Record revision' }).click();
	await expect(pointer).toContainText('Current: bbbb2222');
	await page.getByRole('button', { name: 'Save revision' }).click();
	await expect(pointer).toContainText('Saved: bbbb2222');
	await outline.getByRole('button', { name: 'Chapter 1' }).click();
	await page.keyboard.insertText('Unrecorded ');

	await toggleTrialPlugin(page, 'Project Outline', false);
	await expect(outline).toHaveCount(0);
	await expect(editor).toContainText('Unrecorded First.');
	await expect(pointer).toContainText('Current: bbbb2222');
	await toggleTrialPlugin(page, 'Project Outline', true);
	await expect(outline.getByRole('button', { name: 'Chapter 1' })).toHaveAttribute(
		'aria-current',
		'true',
	);
	await expect(page.getByRole('list', { name: 'Retained revisions' })).toContainText('aaaa1111');
	await expect(editor).toBeFocused();
	await page.keyboard.insertText('still here. ');
	await expect(editor).toContainText('Unrecorded still here. First.');
	expect(await mounted?.evaluate((element) => element.isConnected)).toBe(true);

	const reopenedSidebar = await outline.elementHandle();
	const loadedMenu = await openProjectMenu();
	await expect(loadedMenu.getByRole('menuitem', { name: 'Open Project…' })).toBeDisabled();
	await loadedMenu.getByRole('menuitem', { name: 'Close Project' }).click();
	const prompt = page.getByRole('dialog', { name: 'Close with unsaved edits?' });
	await expect(prompt).toBeVisible();
	await prompt.getByRole('button', { name: 'Stay Open' }).click();
	await expect(editor).toContainText('Unrecorded still here. First.');
	const closeCount = () => page.evaluate(() => Reflect.get(window, 'trialCloseCount') ?? 0);
	expect(await closeCount()).toBe(0);
	const closeMenu = await openProjectMenu();
	await closeMenu.getByRole('menuitem', { name: 'Close Project' }).click();
	await prompt.getByRole('button', { name: 'Discard Unsaved Edits' }).click();
	await expect(outline.getByText('No project loaded')).toBeVisible();
	await expect(editor).toHaveCount(0);
	await expect(pointer).toHaveCount(0);
	expect(await closeCount()).toBe(1);
	expect(await reopenedSidebar?.evaluate((element) => element.isConnected)).toBe(true);
	const again = await openProjectMenu();
	await again.getByRole('menuitem', { name: 'Open Project…' }).click();
	await expect(editor).toContainText('First.');
	await expect(editor).not.toContainText(/Unrecorded|Recorded/);
	await expect(pointer).toContainText('Current: aaaa1111');
	const cleanMenu = await openProjectMenu();
	await cleanMenu.getByRole('menuitem', { name: 'Close Project' }).click();
	await expect(outline.getByText('No project loaded')).toBeVisible();
	await expect(prompt).not.toBeVisible();
	expect(await closeCount()).toBe(2);
});

async function dragCommitHistory(page: Page, target: Locator): Promise<void> {
	const grip = page.getByRole('button', { name: 'Drag Commit History', exact: true });
	await grip.scrollIntoViewIfNeeded();
	const source = (await grip.boundingBox())!;
	const x = source.x + source.width / 2;
	const y = source.y + source.height / 2;
	await page.mouse.move(x, y);
	await page.mouse.down();
	await page.mouse.move(x - 8, y + 8, { steps: 4 });
	await expect(page.locator('[data-dock-dragging="true"]')).toHaveCount(1);
	await expect(target).toBeVisible();
	const destination = (await target.boundingBox())!;
	await page.mouse.move(
		destination.x + destination.width / 2,
		destination.y + destination.height / 2,
		{ steps: 20 },
	);
	await page.mouse.up();
	await expect(page.locator('[data-dock-dragging="true"]')).toHaveCount(0);
	await expect(page.locator('.dock-gap')).toHaveCount(0);
}

test('the Commit History graph keeps both forks after saving and reopening one', async ({
	page,
}) => {
	const paragraph = (text: string) =>
		JSON.stringify({
			type: 'doc',
			content: [{ type: 'paragraph', content: [{ type: 'text', text }] }],
		});
	await installBranchingHistory(page, {
		...sample,
		documents: [paragraph('Base text.'), paragraph('Second chapter.')],
	});
	await page.goto('/?case=git-history-workspace&contiguous=1');
	const graph = page.getByRole('region', { name: 'Commit History', exact: true });
	await expect(graph.getByText('No project loaded')).toBeVisible();
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	const outline = page.getByRole('navigation', { name: 'Project outline' });
	const title = page.getByRole('textbox', { name: 'Outline title' });
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	const record = page.getByRole('button', { name: 'Record revision' });
	const a = graph.locator('[data-revision="aaaa1111"]');
	const b = graph.locator('[data-revision="bbbb2222"]');
	const c = graph.locator('[data-revision="cccc3333"]');
	async function recordBranch(label: string) {
		await title.fill(label);
		await outline.getByRole('button', { name: 'Chapter 1' }).click();
		await page.keyboard.insertText(`${label}: `);
		await record.click();
	}
	await expect(a.getByText('Current', { exact: true })).toBeVisible();
	await recordBranch('Branch B');
	await expect(b.getByText('Current', { exact: true })).toBeVisible();
	await expect(a.getByText('Saved', { exact: true })).toBeVisible();
	await a.getByRole('button').click();
	await expect(editor).toContainText('Base text.');
	await expect(editor).not.toContainText('Branch B');
	await recordBranch('Branch C');
	await expect(c.getByText('Current', { exact: true })).toBeVisible();
	await expect(b).toHaveAttribute('data-parent-revision', 'aaaa1111');
	await expect(c).toHaveAttribute('data-parent-revision', 'aaaa1111');
	await expect(graph.getByText('Next revision continues from Branch C (cccc3333).')).toBeVisible();
	await expect(graph.locator('svg path').first()).toBeAttached();

	await b.getByRole('button').click();
	await expect(editor).toContainText('Branch B: Base text.');
	await page.getByRole('button', { name: 'Save revision' }).click();
	await expect(b.getByText('Saved', { exact: true })).toBeVisible();
	await c.getByRole('button').click();
	await expect(editor).toContainText('Branch C: Base text.');
	await expect(c.getByText('Current', { exact: true })).toBeVisible();
	await expect(b.getByText('Saved', { exact: true })).toBeVisible();
	await page.getByRole('button', { name: 'Reopen saved revision' }).click();
	await expect(b.getByText('Current', { exact: true })).toBeVisible();
	await expect(graph.getByRole('listitem')).toHaveCount(3);
	await expect(a.getByRole('button')).toBeEnabled();
	await expect(c.getByRole('button')).toBeEnabled();

	await outline.getByRole('button', { name: 'Chapter 1' }).click();
	await page.keyboard.insertText('Keep draft. ');
	await c.getByRole('button').focus();
	await page.keyboard.press('Enter');
	await expect(page.getByRole('alert')).toContainText('Record the current edits');
	await expect(editor).toContainText('Keep draft. Branch B: Base text.');
	await expect(b.getByText('Current', { exact: true })).toBeVisible();
	await expect(b.getByText('Saved', { exact: true })).toBeVisible();
	const mounted = await editor.elementHandle();
	const grip = { name: 'Drag Commit History', exact: true };
	const right = page.locator('[data-dock="INLINE_END"]');
	const left = page.locator('[data-dock="INLINE_START"]');
	const bottom = page.locator('[data-dock="WINDOW_BLOCK_END"]');
	await expect(right.getByRole('button', grip)).toBeVisible();
	for (const dock of [left, bottom]) {
		await dragCommitHistory(page, dock.locator('.dock-gap').last());
		await expect(dock.getByRole('button', grip)).toBeVisible();
		await expect(graph.getByRole('listitem')).toHaveCount(3);
	}
	await dragCommitHistory(page, page.locator('main.main'));
	const floater = page.locator('.floater');
	await expect(floater.getByRole('button', grip)).toBeVisible();
	await expect(floater.getByRole('region', { name: 'Commit History' })).toBeVisible();
	// The pointer sensor suppresses clicks briefly after release.
	await page.waitForTimeout(60);
	await toggleTrialPlugin(page, 'Commit History', false);
	await expect(graph).toHaveCount(0);
	await toggleTrialPlugin(page, 'Commit History', true);
	await expect(floater.getByRole('region', { name: 'Commit History' })).toBeVisible();
	await expect(graph.getByRole('listitem')).toHaveCount(3);
	await expect(editor).toContainText('Keep draft. Branch B: Base text.');
	expect(await mounted?.evaluate((element) => element.isConnected)).toBe(true);
});

test('a failed branch switch leaves the current draft and caret intact and can be retried', async ({
	page,
}) => {
	await installBranchingHistory(page, {
		...sample,
		documents: [
			clipboardChapter([clipboardParagraph('Base text.')]),
			clipboardChapter([clipboardParagraph('Second chapter.')]),
		],
	});
	await page.goto('/?case=git-history-workspace&contiguous=1');
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	const outline = page.getByRole('navigation', { name: 'Project outline' });
	const first = outline.getByRole('button', { name: 'Chapter 1' });
	const graph = page.getByRole('region', { name: 'Commit History' });
	const a = graph.locator('[data-revision="aaaa1111"]');
	const b = graph.locator('[data-revision="bbbb2222"]');
	const c = graph.locator('[data-revision="cccc3333"]');
	const record = page.getByRole('button', { name: 'Record revision' });
	await first.click();
	await page.keyboard.insertText('Branch B. ');
	await record.click();
	await a.getByRole('button').click();
	await expect(editor).toContainText('Base text.');
	await first.click();
	await page.keyboard.insertText('Branch C. ');
	await record.click();
	await b.getByRole('button').click();
	await expect(editor).toContainText('Branch B. Base text.');
	await page.getByRole('button', { name: 'Save revision' }).click();
	await expect(b.getByText('Saved', { exact: true })).toBeVisible();
	await first.click();
	await page.keyboard.press('ArrowRight');
	const caret = () =>
		page.evaluate(() => {
			const selection = window.getSelection();
			return [selection?.focusNode?.textContent, selection?.focusOffset];
		});
	await expect.poll(caret).toEqual(['Branch B. Base text.', 1]);
	const mounted = await editor.elementHandle();
	await page.evaluate(() => {
		const original = HTMLElement.prototype.getBoundingClientRect;
		let fail = true;
		HTMLElement.prototype.getBoundingClientRect = function () {
			if (fail && this.matches('.revision-stage p') && this.textContent?.includes('Branch C.')) {
				fail = false;
				throw new Error('Injected target layout failure');
			}
			return original.call(this);
		};
	});
	await c.getByRole('button').click();
	await expect(page.getByRole('alert')).toHaveText('Injected target layout failure');
	await expect(b.getByText('Current', { exact: true })).toBeVisible();
	await expect(b.getByText('Saved', { exact: true })).toBeVisible();
	await expect(editor).toContainText('Branch B. Base text.');
	expect(await mounted?.evaluate((element) => element.isConnected)).toBe(true);
	expect(await page.evaluate(() => Reflect.get(window, 'trialLastVisit'))).toBe('bbbb2222');
	await editor.focus();
	await expect.poll(caret).toEqual(['Branch B. Base text.', 1]);

	// If confirmation succeeds but the reply is lost, use the native status to finish the swap.
	await page.evaluate(() => Reflect.set(window, 'trialLoseVisitReply', true));
	await c.getByRole('button').click();
	await expect(c.getByText('Current', { exact: true })).toBeVisible();
	await expect(b.getByText('Saved', { exact: true })).toBeVisible();
	await expect(editor).toContainText('Branch C. Base text.');
	await expect(editor).toHaveAttribute('contenteditable', 'true');
	await expect(page.getByRole('alert')).toHaveCount(0);
});

test('cooperative staging leaves the outgoing revision visible and locked until confirmation', async ({
	page,
}) => {
	const tail = 'After the explicit break in Chapter 1.';
	const base = {
		...sample,
		documents: [
			clipboardChapter([
				clipboardParagraph('First.'),
				{ type: 'pageEnd' },
				clipboardParagraph(tail),
			]),
			clipboardChapter([clipboardParagraph('Second.')]),
		],
	};
	const branch = (label: 'B' | 'C') => ({
		...base,
		title: `Generated branch ${label}`,
		documents: [base.documents[0].replace(tail, `${label} ${tail}`), base.documents[1]],
	});
	await installBranchingHistory(page, base, { b: branch('B'), c: branch('C') });
	await page.addInitScript(() => {
		const watch = new MutationObserver(() => {
			const staged = document.querySelector(
				'.revision-stage .ProseMirror[contenteditable="false"]',
			);
			if (!staged) {
				return;
			}
			watch.disconnect();
			const source = document.querySelector('[data-testid="git-editable-chapter"] .ProseMirror');
			const labels = document.querySelector('[data-testid="git-trial-current"]');
			Reflect.set(window, 'stateDuringStage', {
				locked: source?.getAttribute('contenteditable') === 'false',
				source: source?.textContent,
				target: staged.textContent,
				labels: labels?.textContent,
				confirmed: Reflect.has(window, 'trialLastVisit'),
			});
		});
		watch.observe(document, {
			subtree: true,
			childList: true,
			attributes: true,
			attributeFilter: ['contenteditable'],
		});
	});
	await page.goto('/?case=git-history-workspace&contiguous=1&scale=2&switch=cooperative');
	await expect
		.poll(() => page.evaluate(() => Reflect.get(window, 'trialBenchmarkReport')))
		.toMatchObject({
			strategy: 'git-workspace-scale-staged-switch-cooperative-2',
			phases: [
				{ action: 'open' },
				{ action: 'switch-branch', capReached: false, confirmNativeMs: 0 },
			],
		});
	expect(await page.evaluate(() => Reflect.get(window, 'stateDuringStage'))).toEqual({
		locked: true,
		source: expect.stringContaining(`B ${tail}`),
		target: expect.stringContaining(`C ${tail}`),
		labels: 'Current: bbbb2222 · Saved: bbbb2222',
		confirmed: false,
	});
	await expect(page.getByTestId('git-trial-current')).toHaveText(
		'Current: cccc3333 · Saved: bbbb2222',
	);
});

for (const scenario of [
	{ name: 'keeps the saved revision when the first viewport fails', failPrefix: true },
	{ name: 'completes idle layout and keeps a first edit that cancels it' },
	{ name: 'restarts from the verified draft after two wrapping edits', restart: true },
]) {
	const { name, failPrefix, restart } = scenario;
	test(`viewport-first switching ${name}`, async ({ page }) => {
		const tail = 'After the explicit break in Chapter 1.';
		const firstBody = clipboardChapter([
			{ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'Chapter 1' }] },
			clipboardParagraph('The lantern swung above the empty road. '.repeat(10).trimEnd()),
			{ type: 'pageEnd' },
			clipboardParagraph(tail),
		]);
		const base = {
			...sample,
			documents: [firstBody, clipboardChapter([clipboardParagraph('Second chapter.')])],
		};
		const branch = (label: 'B' | 'C') => ({
			...base,
			title: `Generated branch ${label}`,
			documents: [firstBody.replace(tail, `${label} ${tail}`), base.documents[1]],
		});
		await installBranchingHistory(page, base, { b: branch('B'), c: branch('C') });
		if (failPrefix) {
			await page.addInitScript(() => {
				const original = HTMLElement.prototype.getBoundingClientRect;
				HTMLElement.prototype.getBoundingClientRect = function () {
					if (this.matches('.revision-stage .prosemirror-page')) {
						throw new Error('Injected viewport prefix failure');
					}
					return original.call(this);
				};
			});
		}
		const mode = restart ? 'viewport-restart' : 'viewport';
		await page.goto(`/?case=git-history-workspace&contiguous=1&scale=2&switch=${mode}`);
		const readReport = () => page.evaluate(() => Reflect.get(window, 'trialBenchmarkReport'));
		await expect.poll(readReport).toMatchObject({
			strategy: `git-workspace-scale-${restart ? 'viewport-restart' : 'viewport-switch'}-2`,
			phases: [{ action: 'open' }, { action: 'switch-branch', capReached: false }],
			...(failPrefix
				? { error: 'Injected viewport prefix failure' }
				: {
						viewportSwitch: {
							completed: { status: 'completed' },
							afterEdit: { status: 'cancelled' },
						},
					}),
		});
		const report = await readReport();
		const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
		await expect(editor).toHaveAttribute('contenteditable', 'true');
		if (failPrefix) {
			expect(await page.evaluate(() => Reflect.get(window, 'trialLastVisit'))).toBeUndefined();
			await expect(editor).not.toContainText('Edit Chapter 1');
		} else {
			expect(report).not.toHaveProperty('error');
			expect(report.phases[1].prefixPages).toBeLessThan(report.phases[1].targetPages);
			expect(report.viewportSwitch.completed.steps).toBeGreaterThan(0);
			if (restart) {
				expect(report.viewportSwitch.restarted).toMatchObject({
					superseded: { status: 'cancelled' },
					finished: { status: 'completed' },
				});
				expect(report.viewportSwitch.restarted.pages).toBeGreaterThan(report.phases[1].targetPages);
				await expect(editor).toContainText('Second edit.');
			} else {
				await expect(editor).toContainText('Edit Chapter 1');
			}
		}
		await expect(editor).toContainText(`B ${tail}`);
		await expect(page.getByTestId('git-trial-current')).toHaveText(
			'Current: bbbb2222 · Saved: bbbb2222',
		);
	});
}

for (const beforeBreak of [false, true]) {
	test(`viewport restart finishes layout and records a typing burst ${beforeBreak ? 'before an explicit break' : 'at the manuscript end'}`, async ({
		page,
	}) => {
		const lastParagraph = 'End of the sixteenth chapter.';
		const lastInput = 'Last note in the burst. ';
		const firstTail = 'After the explicit break in Chapter 1.';
		const opening = 'The lantern swung above the empty road. '.repeat(10).trimEnd();
		const outline = Array.from({ length: 16 }, (_, index) => ({
			id: String(index + 1),
			title: `Chapter ${index + 1}`,
		}));
		const documents = outline.map(({ title }, index) =>
			clipboardChapter([
				{ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: title }] },
				clipboardParagraph(opening),
				{ type: 'pageEnd' },
				clipboardParagraph(
					index === outline.length - 1 ? lastParagraph : `After the explicit break in ${title}.`,
				),
			]),
		);
		const base = { ...sample, outline, documents };
		const branch = (label: 'B' | 'C') => ({
			...base,
			title: `Generated branch ${label}`,
			documents: [documents[0].replace(firstTail, `${label} ${firstTail}`), ...documents.slice(1)],
		});
		await installBranchingHistory(page, base, { b: branch('B'), c: branch('C') });
		await page.addInitScript((lastInput) => {
			let afterLastInput = false;
			document.addEventListener(
				'beforeinput',
				(event) => {
					if (event instanceof InputEvent && event.data === lastInput) {
						afterLastInput = true;
					}
				},
				{ capture: true },
			);
			document.addEventListener('viewport-tail-settled', (event) => {
				if (afterLastInput && event instanceof CustomEvent && event.detail.status !== 'cancelled') {
					Reflect.set(window, 'layoutAfterBurst', event.detail);
				}
			});
		}, lastInput);
		await page.goto('/?case=git-history-workspace&contiguous=1&scale=16&switch=viewport-restart');
		const readReport = () => page.evaluate(() => Reflect.get(window, 'trialBenchmarkReport'));
		await expect.poll(readReport).toMatchObject({
			strategy: 'git-workspace-scale-viewport-restart-16',
			viewportSwitch: { restarted: { finished: { status: 'completed' } } },
		});
		const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
		const target = editor
			.locator('p')
			.filter({ hasText: beforeBreak ? 'The lantern swung above the empty road.' : lastParagraph })
			.first();
		const chunks = [
			'The opening passage now fills an extra page. '.repeat(16),
			...Array.from({ length: 10 }, (_, index) => `Note ${index + 1} adds another line of text. `),
			lastInput,
		];
		await editor.focus();
		await target.evaluate((block) => {
			const start = block.firstChild!;
			window.getSelection()!.setBaseAndExtent(start, 0, start, 0);
		});
		const frame = () =>
			page.evaluate(() => new Promise<void>((resolve) => requestAnimationFrame(() => resolve())));
		await frame();
		await page.keyboard.insertText(chunks[0]);
		const moved = editor.locator('p[data-peer="true"]').filter({ hasText: 'The opening passage' });
		await expect(moved.first()).toBeAttached();
		for (const chunk of chunks.slice(1)) {
			await frame();
			await page.keyboard.insertText(chunk);
		}
		const layoutAfterBurst = () => page.evaluate(() => Reflect.get(window, 'layoutAfterBurst'));
		await expect.poll(layoutAfterBurst).toBeDefined();
		const layout = await layoutAfterBurst();
		expect(layout.status, JSON.stringify(layout)).toBe('completed');
		await expect(editor).toHaveAttribute('contenteditable', 'true');
		await expect
			.poll(() =>
				editor.evaluate((element) => {
					const caret = window.getSelection();
					if (!caret?.focusNode || !caret.isCollapsed || !element.contains(caret.focusNode)) {
						return false;
					}
					const before = document.createRange();
					before.selectNodeContents(element);
					before.setEnd(caret.focusNode, caret.focusOffset);
					return before.toString().trimEnd().endsWith('Last note in the burst.');
				}),
			)
			.toBe(true);

		await page.getByRole('button', { name: 'Record revision' }).click();
		await expect(page.getByTestId('git-trial-current')).toHaveText(
			'Current: new3 · Saved: bbbb2222',
		);
		const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
		const expected = documents.map((body) => JSON.parse(body));
		if (beforeBreak) {
			expected[0].content[1].content[0].text = `${chunks.join('')}${opening}`;
		} else {
			expected[expected.length - 1].content[3].content[0].text =
				`${chunks.join('')}${lastParagraph}`;
		}
		expected[0].content[3].content[0].text = `${'New paragraph text spans the page. '.repeat(22)}Second edit. B ${firstTail}`;
		expect(capture.outline).toEqual(outline);
		expect(capture.documents.map((body: string) => JSON.parse(body))).toEqual(expected);
	});
}

type ClipboardPayload = { html: string; text: string };

async function clipboardEvent(
	editor: Locator,
	kind: 'copy' | 'cut' | 'paste',
	payload?: ClipboardPayload,
) {
	return editor.evaluate(
		async (element, { kind, payload }) => {
			// Let the browser deliver selectionchange before dispatching the clipboard event.
			await new Promise<void>((resolve) =>
				requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
			);
			const clipboardData = new DataTransfer();
			if (payload) {
				clipboardData.setData('text/plain', payload.text);
				clipboardData.setData('text/html', payload.html);
			}
			element.dispatchEvent(
				new ClipboardEvent(kind, { bubbles: true, cancelable: true, clipboardData }),
			);
			return {
				html: clipboardData.getData('text/html'),
				text: clipboardData.getData('text/plain'),
			};
		},
		{ kind, payload },
	);
}

function clipboardParagraph(text: string) {
	return { type: 'paragraph', content: [{ type: 'text', text }] };
}

function clipboardChapter(content: object[]): string {
	return JSON.stringify({ type: 'doc', content });
}

test('continuous clipboard copies across automatic pages and records a formatted replacement', async ({
	page,
}) => {
	const long = 'The lantern still lights the harbor. '.repeat(24).trimEnd();
	const pageEnd = { type: 'pageEnd' };
	const tail = clipboardParagraph('After the explicit break.');
	const next = clipboardChapter([clipboardParagraph('Next chapter.')]);
	const source = {
		...sample,
		documents: [clipboardChapter([clipboardParagraph(long), pageEnd, tail]), next],
	};
	await installBranchingHistory(page, source);
	await page.goto('/?case=git-history-workspace&contiguous=1');
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	await expect(editor.locator('p[data-peer="true"]').first()).toBeAttached();
	await editor.focus();
	const split = await editor.evaluate((element) => {
		const first = element.querySelector('p')!.firstChild!;
		const second = element.querySelector('p[data-peer="true"]')!.firstChild!;
		const at = first.textContent!.length;
		window.getSelection()!.setBaseAndExtent(second, 5, first, at - 5);
		return at;
	});
	const copied = await clipboardEvent(editor, 'copy');
	expect(copied.text).toBe(long.slice(split - 5, split + 5));
	expect(copied.html).not.toContain('prosemirror-page');
	await clipboardEvent(editor, 'paste', { text: 'Unsupported', html: '<h2>Unsupported</h2>' });
	await expect(page.getByRole('alert')).toContainText('Use paragraphs or complete headings');
	await expect(editor).not.toContainText('Unsupported');
	await clipboardEvent(editor, 'paste', { text: 'PORT', html: '<p><strong>PORT</strong></p>' });
	await expect(editor.locator('strong')).toHaveText('PORT');
	await page.getByRole('button', { name: 'Record revision' }).click();
	await expect(page.getByTestId('git-trial-current')).toContainText('Current: bbbb2222');
	const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
	expect(capture.outline).toEqual(sample.outline);
	expect(JSON.parse(capture.documents[0])).toEqual({
		type: 'doc',
		content: [
			{
				type: 'paragraph',
				content: [
					{ type: 'text', text: long.slice(0, split - 5) },
					{ type: 'text', text: 'PORT', marks: [{ type: 'bold' }] },
					{ type: 'text', text: long.slice(split + 5) },
				],
			},
			pageEnd,
			tail,
		],
	});
	expect(capture.documents[1]).toBe(next);
	await page.getByRole('button', { name: 'Undo revision' }).click();
	await expect(editor.locator('strong')).toHaveCount(0);
	await page.getByRole('button', { name: /bbbb2222/ }).click();
	await expect(editor.locator('strong')).toHaveText('PORT');
});

async function observeClipboardLayout(
	page: Page,
	kind: 'cut' | 'paste',
	failure?: 'stage' | 'tail',
) {
	await page.evaluate(
		({ kind, failure }) => {
			document.addEventListener('viewport-tail-settled', (event) => {
				if (event instanceof CustomEvent && event.detail.status !== 'cancelled') {
					Reflect.set(window, 'clipboardTail', event.detail);
				}
			});
			if (!failure) {
				return;
			}
			let tailArmed = false;
			document.addEventListener(
				kind,
				() => {
					queueMicrotask(() => {
						tailArmed = true;
					});
				},
				{ once: true },
			);
			const original = HTMLElement.prototype.getBoundingClientRect;
			HTMLElement.prototype.getBoundingClientRect = function () {
				const inStage = this.matches('.revision-stage .prosemirror-page');
				const inLiveEditor = this.matches('[data-testid="git-editable-chapter"] .prosemirror-page');
				const failStage = failure === 'stage' && inStage;
				const failTail = failure === 'tail' && tailArmed && !inStage && inLiveEditor;
				if (failStage || failTail) {
					HTMLElement.prototype.getBoundingClientRect = original;
					const label = kind === 'cut' ? 'Cut' : 'Paste';
					throw new Error(`Injected ${label} ${failure} failure`);
				}
				return original.call(this);
			};
		},
		{ kind, failure },
	);
	return () => page.evaluate(() => Reflect.get(window, 'clipboardTail'));
}

function boldParagraph(text: string) {
	return { type: 'paragraph', content: [{ type: 'text', text, marks: [{ type: 'bold' }] }] };
}

type SplitParagraphTrialOptions = {
	profilePaste?: boolean | 'breakdown' | 'trace';
	extraParagraphs?: number;
	pasteStage?: 'through-break' | 'local';
	omitTargetBreak?: boolean;
	nonTargetText?: string;
};

async function openSplitParagraphTrial(
	page: Page,
	scale: number,
	targetIndex: number,
	text: string,
	{
		profilePaste = false,
		extraParagraphs = 0,
		pasteStage,
		omitTargetBreak = false,
		nonTargetText = text,
	}: SplitParagraphTrialOptions = {},
) {
	const firstTail = 'After the explicit break in Chapter 1.';
	const outline = Array.from({ length: scale }, (_, index) => ({
		id: String(index + 1),
		title: `Chapter ${index + 1}`,
	}));
	const extras = Array.from({ length: extraParagraphs }, () =>
		clipboardParagraph('A candle still burned by the harbor gate.'),
	);
	const documents = outline.map(({ title }, index) =>
		clipboardChapter([
			index === targetIndex ? boldParagraph(text) : clipboardParagraph(nonTargetText),
			...(omitTargetBreak && index === targetIndex ? [] : [{ type: 'pageEnd' }]),
			clipboardParagraph(`After the explicit break in ${title}.`),
			...extras,
		]),
	);
	const base = { ...sample, outline, documents };
	const branch = (label: 'B' | 'C') => ({
		...base,
		title: `Generated branch ${label}`,
		documents: [documents[0].replace(firstTail, `${label} ${firstTail}`), ...documents.slice(1)],
	});
	await installBranchingHistory(page, base, { b: branch('B'), c: branch('C') });
	const profileQuery =
		typeof profilePaste === 'string'
			? `&profilePaste=${profilePaste}`
			: profilePaste
				? '&profilePaste=1'
				: '';
	const stageQuery = pasteStage ? `&pasteStage=${pasteStage}` : '';
	await page.goto(
		`/?case=git-history-workspace&contiguous=1&scale=${scale}&switch=viewport-restart${profileQuery}${stageQuery}`,
	);
	const readReport = () => page.evaluate(() => Reflect.get(window, 'trialBenchmarkReport'));
	await expect
		.poll(readReport, { message: 'Waiting for the viewport-restart setup report', timeout: 12000 })
		.toBeDefined();
	const report = await readReport();
	expect(report, `Viewport-restart setup report: ${JSON.stringify(report)}`).toMatchObject({
		strategy: `git-workspace-scale-viewport-restart-${scale}`,
		viewportSwitch: { restarted: { finished: { status: 'completed' } } },
	});
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	await editor.focus();
	const expected = documents.map((body) => JSON.parse(body));
	const inserted = 'New paragraph text spans the page. '.repeat(22);
	expected[0].content[2] = clipboardParagraph(`${inserted}Second edit. B ${firstTail}`);
	return { editor, outline, expected };
}

for (const { scale, late, failure } of [
	{ scale: 2 },
	{ scale: 16 },
	{ scale: 16, late: true },
	{ scale: 16, failure: 'stage' as const },
	{ scale: 16, failure: 'tail' as const },
]) {
	const scenario = late ? ' near the manuscript end' : failure ? ` with a ${failure} failure` : '';
	test(`viewport restart cuts across an automatic page boundary at ${scale} chapters${scenario}`, async ({
		page,
	}) => {
		const targetIndex = late ? scale - 1 : 0;
		const opening = 'The lantern still lights the harbor. '.repeat(24).trimEnd();
		const { editor, outline, expected } = await openSplitParagraphTrial(
			page,
			scale,
			targetIndex,
			opening,
		);
		const split = await editor.evaluate((element) => {
			const [first, second] = element.querySelectorAll('p strong');
			if (first.closest('.prosemirror-page') === second.closest('.prosemirror-page')) {
				throw new Error('The formatted paragraph did not cross an automatic page boundary.');
			}
			const at = first.textContent!.length;
			window.getSelection()!.setBaseAndExtent(second.firstChild!, 5, first.firstChild!, at - 5);
			return at;
		});
		const readTail = await observeClipboardLayout(page, 'cut', failure);
		const priorClipboard = {
			text: 'Existing clipboard text',
			html: '<p>Existing clipboard text</p>',
		};
		const cut = await clipboardEvent(
			editor,
			'cut',
			failure === 'stage' ? priorClipboard : undefined,
		);
		const removed = opening.slice(split - 5, split + 5);
		if (failure === 'stage') {
			expect(cut).toEqual(priorClipboard);
			await expect(page.getByRole('alert')).toHaveText('Injected Cut stage failure');
			const liveOpening = (await editor.locator('p strong').allTextContents()).join('');
			expect(liveOpening).toBe(opening);
			const retainedSelection = await editor.evaluate((element) => {
				const [first, second] = element.querySelectorAll('p strong');
				const selection = window.getSelection();
				return {
					backward:
						selection?.anchorNode === second.firstChild &&
						selection?.focusNode === first.firstChild,
					anchor: selection?.anchorOffset,
					focus: selection?.focusOffset,
				};
			});
			expect(retainedSelection).toEqual({ backward: true, anchor: 5, focus: split - 5 });
		} else {
			await expect
				.poll(readTail)
				.toMatchObject(
					failure === 'tail'
						? { status: 'failed', error: expect.stringContaining('Injected Cut tail failure') }
						: { status: 'completed' },
				);
			if (late) {
				expect((await readTail()).from).toBeGreaterThan(40);
			}
			await expect(page.getByRole('alert')).toHaveCount(0);
			await verifyCutClipboardAndCaret(page, editor, cut, removed, opening.slice(0, split - 5));
		}
		await expect(page.getByTestId('git-trial-current')).toHaveText(
			'Current: bbbb2222 · Saved: bbbb2222',
		);
		await page.getByRole('button', { name: 'Record revision' }).click();
		await expect(page.getByTestId('git-trial-current')).toHaveText(
			'Current: new3 · Saved: bbbb2222',
		);
		const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
		if (failure !== 'stage') {
			const remaining = opening.slice(0, split - 5) + opening.slice(split + 5);
			expected[targetIndex].content[0] = boldParagraph(remaining);
		}
		expect(capture.outline).toEqual(outline);
		expect(capture.documents.map((body: string) => JSON.parse(body))).toEqual(expected);
	});
}

async function verifyCutClipboardAndCaret(
	page: Page,
	editor: Locator,
	cut: ClipboardPayload,
	removed: string,
	expectedBeforeCaret: string,
) {
	expect(cut.text).toBe(removed);
	const markup = await page.evaluate((html) => {
		const body = new DOMParser().parseFromString(html, 'text/html').body;
		return [...body.querySelectorAll('*')].map((element) => ({
			tag: element.localName,
			text: element.textContent,
		}));
	}, cut.html);
	expect(markup).toEqual([
		{ tag: 'p', text: cut.text },
		{ tag: 'strong', text: cut.text },
	]);

	expect(await textBeforeBoldCaret(editor)).toBe(expectedBeforeCaret);
}

function textBeforeBoldCaret(editor: Locator) {
	return editor.evaluate((element) => {
		const selection = window.getSelection();
		if (!selection?.focusNode || !selection.isCollapsed || !element.contains(selection.focusNode)) {
			return null;
		}
		const range = document.createRange();
		range.setStart(element.querySelector('p strong')!.firstChild!, 0);
		range.setEnd(selection.focusNode, selection.focusOffset);
		return range.toString();
	});
}

type DeletionProbe = {
	key: 'Backspace' | 'Delete';
	position: 'start' | 'boundary' | 'range';
	startOffset: number;
	length: number;
};

async function selectForDeletion(editor: Locator, probe: DeletionProbe): Promise<number> {
	return editor.evaluate(async (element, { key, position, startOffset }) => {
		const [first, second] = element.querySelectorAll('p strong');
		if (first.closest('.prosemirror-page') === second.closest('.prosemirror-page')) {
			throw new Error('Expected the formatted paragraph to cross an automatic page boundary.');
		}
		const selection = window.getSelection()!;
		const split = first.textContent!.length;
		if (position === 'range') {
			selection.setBaseAndExtent(second.firstChild!, 5, first.firstChild!, split - 5);
		} else if (position === 'boundary') {
			const backward = key === 'Backspace';
			const fragment = backward ? second : first;
			selection.collapse(fragment.firstChild!, backward ? 0 : split);
		} else {
			selection.collapse(first.firstChild!, startOffset);
		}
		await new Promise<void>((resolve) =>
			requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
		);
		return split;
	}, probe);
}

for (const scale of [2, 16]) {
	test(`viewport restart records keyboard deletion within a split paragraph at ${scale} chapters`, async ({
		page,
	}) => {
		const targetIndex = scale === 16 ? scale - 1 : 0;
		const combined = 'e\u0301';
		const emoji = '👩🏽‍💻';
		const opening =
			`${combined}${emoji} The lantern still lights the harbor. ${'The road was dark. '.repeat(45)}`.trimEnd();
		const { editor, outline, expected } = await openSplitParagraphTrial(
			page,
			scale,
			targetIndex,
			opening,
		);
		const probes: DeletionProbe[] = [
			{
				key: 'Backspace',
				position: 'start',
				startOffset: combined.length,
				length: combined.length,
			},
			{ key: 'Delete', position: 'start', startOffset: 0, length: emoji.length },
			{ key: 'Backspace', position: 'boundary', startOffset: 0, length: 1 },
			{ key: 'Delete', position: 'boundary', startOffset: 0, length: 1 },
			{ key: 'Backspace', position: 'range', startOffset: 0, length: 10 },
			{ key: 'Delete', position: 'range', startOffset: 0, length: 10 },
		];
		// These probes target exact boundaries in settled pages. The repeat-burst tests
		// separately exercise keys while background layout is still running.
		await page.evaluate(() => {
			const outcomes: string[] = [];
			Reflect.set(window, 'deletionLayoutOutcomes', outcomes);
			document.addEventListener('viewport-tail-settled', (event) => {
				if (event instanceof CustomEvent && event.detail.status !== 'cancelled') {
					outcomes.push(event.detail.status);
				}
			});
		});
		const readOutcomes = (): Promise<string[]> =>
			page.evaluate(() => Reflect.get(window, 'deletionLayoutOutcomes'));
		const expectedOutcomes: string[] = [];
		let text = opening;
		for (const probe of probes) {
			const split = await selectForDeletion(editor, probe);
			const from =
				probe.position === 'start'
					? 0
					: split - (probe.position === 'range' ? 5 : probe.key === 'Backspace' ? 1 : 0);
			const beforeCaret = text.slice(0, from);
			text = beforeCaret + text.slice(from + probe.length);
			await page.keyboard.press(probe.key);
			await expect(page.getByRole('alert')).toHaveCount(0);
			expectedOutcomes.push('completed');
			await expect.poll(readOutcomes).toEqual(expectedOutcomes);
			const visible = (await editor.locator('p strong').allTextContents()).join('');

			expect(visible, `${probe.key} at ${probe.position}`).toBe(text);
			expect(await textBeforeBoldCaret(editor)).toBe(beforeCaret);
		}

		await editor.evaluate(async (element) => {
			const last = Array.from(element.querySelectorAll('p strong')).at(-1)!;
			window.getSelection()!.collapse(last.lastChild!, last.lastChild!.textContent!.length);
			await new Promise<void>((resolve) =>
				requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
			);
		});
		await page.keyboard.press('Delete');
		await expect(page.getByRole('alert')).toHaveCount(0);
		expect(await textBeforeBoldCaret(editor)).toBe(text);

		await page.getByRole('button', { name: 'Record revision' }).click();
		await expect(page.getByTestId('git-trial-current')).toHaveText(
			'Current: new3 · Saved: bbbb2222',
		);
		const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
		expected[targetIndex].content[0] = boldParagraph(text);
		expect(capture.outline).toEqual(outline);
		expect(capture.documents.map((body: string) => JSON.parse(body))).toEqual(expected);
	});
}

type DeletionBurstReport = {
	samples: { syncMs: number; repeat: boolean; trusted: boolean }[];
	outcomes: { status: string; steps: number; elapsedMs: number }[];
	largestFrameGapMs: number;
};

async function observeDeletionBurst(editor: Locator, key: 'Backspace' | 'Delete', presses: number) {
	await editor.evaluate(
		async (element, { key, presses }) => {
			const samples: DeletionBurstReport['samples'] = [];
			const outcomes: DeletionBurstReport['outcomes'] = [];
			const starts = new WeakMap<KeyboardEvent, number>();
			let lastFrame: number | undefined;
			let largestFrameGapMs = 0;
			let settled = false;
			let started = false;
			const listeners = new AbortController();
			function beginKey(event: KeyboardEvent) {
				if (event.key === key && event.target instanceof Node && element.contains(event.target)) {
					starts.set(event, performance.now());
					started = true;
				}
			}
			function endKey(event: KeyboardEvent) {
				const start = starts.get(event);
				if (start !== undefined) {
					samples.push({
						syncMs: performance.now() - start,
						repeat: event.repeat,
						trusted: event.isTrusted,
					});
				}
			}
			function inspectTail(event: Event) {
				if (event instanceof CustomEvent && started) {
					const { status, steps, elapsedMs } = event.detail;
					outcomes.push({ status, steps, elapsedMs });
					settled ||= samples.length === presses && status !== 'cancelled';
				}
			}
			function measureFrame(now: number) {
				if (started && lastFrame !== undefined) {
					largestFrameGapMs = Math.max(largestFrameGapMs, now - lastFrame);
				}
				lastFrame = now;
				if (settled) {
					listeners.abort();
					Reflect.set(window, 'deletionBurstReport', { samples, outcomes, largestFrameGapMs });
				} else {
					requestAnimationFrame(measureFrame);
				}
			}
			const signal = listeners.signal;
			document.addEventListener('keydown', beginKey, { capture: true, signal });
			document.addEventListener('keydown', endKey, { signal });
			document.addEventListener('viewport-tail-settled', inspectTail, { signal });
			await new Promise<void>((resolve) => {
				requestAnimationFrame((now) => {
					lastFrame = now;
					requestAnimationFrame(measureFrame);
					resolve();
				});
			});
		},
		{ key, presses },
	);
	return (): Promise<DeletionBurstReport | undefined> =>
		editor.page().evaluate(() => Reflect.get(window, 'deletionBurstReport'));
}

for (const scale of [2, 16]) {
	for (const key of ['Backspace', 'Delete'] as const) {
		test(`viewport restart records a ${key} repeat burst at ${scale} chapters`, async ({
			page,
		}, testInfo) => {
			const opening = 'The lantern still lights the harbor. '.repeat(24).trimEnd();
			const { editor, outline, expected } = await openSplitParagraphTrial(page, scale, 0, opening);
			const backward = key === 'Backspace';
			const start = await editor.evaluate(async (element, backward) => {
				const [first, second] = element.querySelectorAll('p strong');
				if (first.closest('.prosemirror-page') === second.closest('.prosemirror-page')) {
					throw new Error('Expected a split paragraph.');
				}
				const split = first.textContent!.length;
				const fragment = backward ? second : first;
				window.getSelection()!.collapse(fragment.firstChild!, backward ? 5 : split - 5);
				await new Promise<void>((resolve) =>
					requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
				);
				return split + (backward ? 5 : -5);
			}, backward);
			const presses = 12;
			const readReport = await observeDeletionBurst(editor, key, presses);
			for (let index = 0; index < presses; index++) {
				await page.keyboard.down(key);
			}
			await page.keyboard.up(key);
			await expect.poll(readReport).toBeDefined();
			const report = await readReport();
			if (!report) {
				throw new Error('The deletion burst did not report its final layout.');
			}
			await testInfo.attach('deletion-burst', {
				body: JSON.stringify(report),
				contentType: 'application/json',
			});
			if (process.env.TRIAL_DELETION_TIMINGS) {
				const syncTimes = report.samples.map(({ syncMs }) => syncMs);
				const cancelled = report.outcomes.filter(({ status }) => status === 'cancelled');
				console.log(
					JSON.stringify({
						browser: testInfo.project.name,
						scale,
						key,
						worstKeyMs: Math.max(...syncTimes),
						largestFrameGapMs: report.largestFrameGapMs,
						cancelled: cancelled.length,
						finalTail: report.outcomes.at(-1),
					}),
				);
			}
			expect(report.samples.map(({ repeat, trusted }) => [repeat, trusted])).toEqual(
				Array.from({ length: presses }, (_, index) => [index > 0, true]),
			);
			expect(report.outcomes.at(-1)).toMatchObject({ status: 'completed' });

			expect(report.outcomes).not.toContainEqual(expect.objectContaining({ status: 'failed' }));
			await expect(page.getByRole('alert')).toHaveCount(0);

			const offset = backward ? start - presses : start;
			const beforeCaret = opening.slice(0, offset);
			const text = beforeCaret + opening.slice(offset + presses);
			expect(await textBeforeBoldCaret(editor)).toBe(beforeCaret);
			await page.getByRole('button', { name: 'Record revision' }).click();
			await expect(page.getByTestId('git-trial-current')).toHaveText(
				'Current: new3 · Saved: bbbb2222',
			);
			const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
			expected[0].content[0] = boldParagraph(text);
			expect(capture.outline).toEqual(outline);
			expect(capture.documents.map((body: string) => JSON.parse(body))).toEqual(expected);
		});
	}
}

for (const key of ['Backspace', 'Delete'] as const) {
	test(`manual repeat opens a clean generated manuscript and reports ${key} without exiting`, async ({
		page,
	}) => {
		const backward = key === 'Backspace';
		const label = backward ? key : 'Forward Delete';
		const opening = 'The lantern still lights the harbor. '.repeat(24).trimEnd();
		const outline = Array.from({ length: 16 }, (_, index) => ({
			id: String(index + 1),
			title: `Chapter ${index + 1}`,
		}));
		const documents = outline.map(({ title }, index) =>
			clipboardChapter([
				index === 0 ? boldParagraph(opening) : clipboardParagraph(title),
				{ type: 'pageEnd' },
				clipboardParagraph(`After the explicit break in ${title}.`),
			]),
		);
		const base = { ...sample, outline, documents };
		await installBranchingHistory(page, base, { b: base, c: base });
		await page.goto(
			'/?case=git-history-workspace&contiguous=1&scale=16&switch=viewport-restart&manualRepeat=1',
		);
		const status = page.getByTestId('manual-repeat-status');
		await expect(status).toContainText('Choose a key');
		const current = page.getByTestId('git-trial-current');
		await expect(current).toHaveText('Current: bbbb2222 · Saved: bbbb2222');
		await page.getByRole('button', { name: `Prepare ${label}` }).click();
		await expect(status).toContainText(`Hold ${label}`);
		const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
		await expect(editor).toBeFocused();
		const before = await textBeforeBoldCaret(editor);
		expect(before).toBeTruthy();
		for (let index = 0; index < 8; index++) {
			await page.keyboard.down(key);
		}
		await page.keyboard.up(key);
		await expect(status).toContainText('8/8 edits applied (7 repeats)');
		await expect(status).toContainText('Final layout: completed');
		await expect(page.getByRole('alert')).toHaveCount(0);
		expect(await page.evaluate(() => Reflect.get(window, 'trialBenchmarkReport'))).toBeUndefined();
		await page.getByRole('button', { name: 'Record revision' }).click();
		await expect(current).toHaveText('Current: new3 · Saved: bbbb2222');
		const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
		const start = before!.length - (backward ? 8 : 0);
		const expected = documents.map((body) => JSON.parse(body));
		expected[0].content[0] = boldParagraph(opening.slice(0, start) + opening.slice(start + 8));
		expect(capture.outline).toEqual(outline);
		expect(capture.documents.map((body: string) => JSON.parse(body))).toEqual(expected);
	});
}

test('manual clipboard selects one authored range across pages for Copy, Cut, and Paste', async ({
	page,
}) => {
	const opening = 'The lantern still lights the harbor. '.repeat(24).trimEnd();
	const pageEnd = { type: 'pageEnd' };
	const tail = clipboardParagraph('After the explicit break.');
	const second = clipboardChapter([clipboardParagraph('Keep the second chapter.')]);
	const documents = [clipboardChapter([boldParagraph(opening), pageEnd, tail]), second];
	await installBranchingHistory(page, { ...sample, documents });
	await page.goto(
		'/?case=git-history-workspace&contiguous=1&scale=2&switch=viewport-restart&manualClipboard=1',
	);
	const status = page.getByTestId('manual-clipboard-status');
	await expect(status).toContainText('Select the sample text');
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	const select = page.getByRole('button', { name: 'Select across automatic page boundary' });
	const record = page.getByRole('button', { name: 'Record revision' });
	const current = page.getByTestId('git-trial-current');
	const split = await editor.evaluate((element) => {
		const [first, second] = element.querySelectorAll('p strong');
		if (first.closest('.prosemirror-page') === second.closest('.prosemirror-page')) {
			throw new Error('Expected an automatic page boundary.');
		}
		return first.textContent!.length;
	});
	const before = opening.slice(0, split - 5);
	const removed = opening.slice(split - 5, split + 5);
	const after = opening.slice(split + 5);
	await select.click();
	await expect(status).toContainText(`Expected clipboard text: ${JSON.stringify(removed)}`);
	await expect(editor).toBeFocused();
	const copy = await clipboardEvent(editor, 'copy');
	expect(copy.text).toBe(removed);
	expect(copy.html).toContain(`<strong>${removed}</strong>`);
	await expect(current).toHaveText('Current: aaaa1111 · Saved: aaaa1111');

	const cut = await clipboardEvent(editor, 'cut');
	await verifyCutClipboardAndCaret(page, editor, cut, removed, before);
	await expect(page.getByRole('alert')).toHaveCount(0);
	await record.click();
	await expect(current).toHaveText('Current: bbbb2222 · Saved: aaaa1111');
	const readCapture = () => page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
	const deletion = await readCapture();
	expect(deletion.outline).toEqual(sample.outline);
	expect(deletion.documents.map((body: string) => JSON.parse(body))).toEqual([
		JSON.parse(clipboardChapter([boldParagraph(before + after), pageEnd, tail])),
		JSON.parse(second),
	]);

	await page.getByRole('button', { name: 'Undo revision' }).click();
	await expect(current).toHaveText('Current: aaaa1111 · Saved: aaaa1111');
	await select.click();
	await expect(status).toContainText(`Expected clipboard text: ${JSON.stringify(removed)}`);
	const paste = { text: 'HARBOR CHECK', html: '<p><em>HARBOR CHECK</em></p>' };
	await clipboardEvent(editor, 'paste', paste);
	await expect
		.poll(async () => (await editor.locator('em').allTextContents()).join(''))
		.toBe(paste.text);
	await expect(page.getByRole('alert')).toHaveCount(0);
	await record.click();
	await expect(current).toHaveText('Current: cccc3333 · Saved: aaaa1111');
	const pasted = await readCapture();
	const paragraph = {
		type: 'paragraph',
		content: [
			boldParagraph(before).content[0],
			{ type: 'text', text: paste.text, marks: [{ type: 'italic' }] },
			boldParagraph(after).content[0],
		],
	};
	expect(pasted.outline).toEqual(sample.outline);
	expect(pasted.documents.map((body: string) => JSON.parse(body))).toEqual([
		JSON.parse(clipboardChapter([paragraph, pageEnd, tail])),
		JSON.parse(second),
	]);
	expect(await page.evaluate(() => Reflect.get(window, 'trialBenchmarkReport'))).toBeUndefined();
});

async function startPasteTrace(page: Page) {
	const session = await page.context().newCDPSession(page);
	const events: unknown[] = [];
	session.on('Tracing.dataCollected', ({ value }) => {
		for (const event of value) {
			events.push(event);
		}
	});
	const completed = new Promise<void>((resolve) =>
		session.once('Tracing.tracingComplete', () => resolve()),
	);
	await session.send('Tracing.start', { categories: 'devtools.timeline,blink.user_timing' });
	return async () => {
		try {
			await session.send('Tracing.end');
			await completed;
			return events;
		} finally {
			await session.detach();
		}
	};
}

const pasteCases: (SplitParagraphTrialOptions & {
	scale: number;
	late?: boolean;
	failure?: 'stage' | 'tail';
})[] = [
	{ scale: 2 },
	{ scale: 8 },
	{ scale: 16 },
	{ scale: 16, late: true },
	{ scale: 16, extraParagraphs: 3 },
	{ scale: 16, failure: 'stage' as const },
	{ scale: 16, failure: 'tail' as const },
	{ scale: 16, pasteStage: 'through-break' },
	{ scale: 16, pasteStage: 'through-break', late: true },
	{ scale: 16, pasteStage: 'through-break', late: true, omitTargetBreak: true },
	{ scale: 16, pasteStage: 'through-break', extraParagraphs: 3 },
	{ scale: 16, pasteStage: 'through-break', failure: 'stage' },
	{ scale: 16, pasteStage: 'through-break', failure: 'tail' },
	{ scale: 16, pasteStage: 'local', late: true },
	{ scale: 16, pasteStage: 'local', late: true, omitTargetBreak: true },
	{ scale: 16, pasteStage: 'local', late: true, failure: 'stage' },
	{ scale: 16, pasteStage: 'local', late: true, failure: 'tail' },
];
for (const { scale, late, failure, extraParagraphs, pasteStage, omitTargetBreak } of pasteCases) {
	const scenario = [
		late && 'near the manuscript end',
		failure && `with a ${failure} failure`,
		extraParagraphs && 'with extra paragraphs',
		pasteStage === 'through-break' && 'with limited staging',
		pasteStage === 'local' && 'with local staging',
		omitTargetBreak && 'without a later break',
	]
		.filter(Boolean)
		.join(' ');
	test(`viewport restart records a formatted paste across an automatic page boundary at ${scale} chapters ${scenario}`, async ({
		page,
	}, testInfo) => {
		const opening = 'The lantern still lights the harbor. '.repeat(24).trimEnd();
		const targetIndex = late ? scale - 1 : 0;
		const trace =
			!failure && testInfo.project.name === 'chromium' && process.env.VIEWPORT_PASTE_TRACE === '1';
		const breakdown = !failure && (trace || process.env.VIEWPORT_PASTE_BREAKDOWN === '1');
		const { editor, outline, expected } = await openSplitParagraphTrial(
			page,
			scale,
			targetIndex,
			opening,
			{
				profilePaste: trace ? 'trace' : breakdown ? 'breakdown' : !failure,
				extraParagraphs,
				pasteStage,
				omitTargetBreak,
			},
		);
		const corpus = await editor.evaluate((element) => {
			document.addEventListener(
				'viewport-paste-profile',
				(event) => {
					if (event instanceof CustomEvent) {
						Reflect.set(window, 'pasteProfile', event.detail);
					}
				},
				{ once: true },
			);
			return {
				pages: element.querySelectorAll('.prosemirror-page').length,
				elements: element.querySelectorAll('*').length,
			};
		});
		const split = await editor.evaluate((element) => {
			const [first, second] = element.querySelectorAll('p strong');
			if (first.closest('.prosemirror-page') === second.closest('.prosemirror-page')) {
				throw new Error('Expected an automatic page boundary.');
			}
			const at = first.textContent!.length;
			window.getSelection()!.setBaseAndExtent(second.firstChild!, 5, first.firstChild!, at - 5);
			return at;
		});
		const before = opening.slice(0, split - 5);
		const after = opening.slice(split + 5);
		const paste = { text: 'HARBOR CHECK', html: '<p><em>HARBOR CHECK</em></p>' };
		const readTail = await observeClipboardLayout(page, 'paste', failure);
		const finishTrace = trace ? await startPasteTrace(page) : undefined;
		try {
			await clipboardEvent(editor, 'paste', paste);
		} finally {
			if (finishTrace) {
				await testInfo.attach('paste-trace', {
					body: JSON.stringify(await finishTrace()),
					contentType: 'application/json',
				});
			}
		}
		if (failure === 'stage') {
			await expect(page.getByRole('alert')).toHaveText('Injected Paste stage failure');
			const visible = (await editor.locator('p strong, p em').allTextContents()).join('');
			expect(visible).toBe(opening);
			const selection = await editor.evaluate((element) => {
				const [first, second] = element.querySelectorAll('p strong');
				const current = window.getSelection();
				return {
					backward:
						current?.anchorNode === second.firstChild && current?.focusNode === first.firstChild,
					anchor: current?.anchorOffset,
					focus: current?.focusOffset,
				};
			});
			expect(selection).toEqual({ backward: true, anchor: 5, focus: split - 5 });
		} else {
			await expect
				.poll(readTail)
				.toMatchObject(
					failure === 'tail'
						? { status: 'failed', error: expect.stringContaining('Injected Paste tail failure') }
						: { status: 'completed' },
				);
			if (late) {
				expect((await readTail()).from).toBeGreaterThan(40);
			}
			await expect(page.getByRole('alert')).toHaveCount(0);
			const visible = (await editor.locator('p strong, p em').allTextContents()).join('');
			expect(visible).toBe(before + paste.text + after);
			expect(await textBeforeBoldCaret(editor)).toBe(before + paste.text);
			expected[targetIndex].content[0] = {
				type: 'paragraph',
				content: [
					boldParagraph(before).content[0],
					{ type: 'text', text: paste.text, marks: [{ type: 'italic' }] },
					boldParagraph(after).content[0],
				],
			};
		}
		const current = page.getByTestId('git-trial-current');
		await expect(current).toHaveText('Current: bbbb2222 · Saved: bbbb2222');
		await page.getByRole('button', { name: 'Record revision' }).click();
		await expect(current).toHaveText('Current: new3 · Saved: bbbb2222');
		const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
		expect(capture.outline).toEqual(outline);
		expect(capture.documents.map((body: string) => JSON.parse(body))).toEqual(expected);
		if (!failure) {
			const profile = await page.evaluate(() => Reflect.get(window, 'pasteProfile'));
			expect(profile).toMatchObject({
				handlerMs: expect.any(Number),
				stageFrom: expect.any(Number),
				stageSteps: expect.any(Number),
				unmountedBlocks: expect.any(Number),
				unmountedLeadingPages: expect.any(Number),
				phasesMs: {
					input: expect.any(Number),
					draft: expect.any(Number),
					stageMount: expect.any(Number),
					paginator: expect.any(Number),
					caretVerification: expect.any(Number),
					stageDispose: expect.any(Number),
					liveUpdate: expect.any(Number),
					publish: expect.any(Number),
				},
			});
			if (pasteStage && !omitTargetBreak) {
				expect(profile.unmountedBlocks).toBeGreaterThan(0);
			} else {
				expect(profile.unmountedBlocks).toBe(0);
			}
			if (pasteStage === 'local') {
				expect(profile.unmountedLeadingPages).toBeGreaterThan(40);
				expect(profile.stageFrom).toBe(0);
			} else {
				expect(profile.unmountedLeadingPages).toBe(0);
			}
			if (breakdown) {
				expect(profile.paginatorSteps).toHaveLength(profile.stageSteps);
				let dispatches = 0;
				let reads = 0;
				for (const step of profile.paginatorSteps) {
					dispatches += step.dispatch.calls;
					reads += step.geometry.calls;
				}
				expect(dispatches).toBeGreaterThan(0);
				expect(reads).toBeGreaterThan(0);
			}
			const settledPages = await editor.evaluate((element) => {
				const pages = element.querySelectorAll(':scope > .prosemirror-page');
				return Array.from(pages, (page) =>
					Array.from(page.children, (block) => ({
						tag: block.tagName,
						text: block.textContent,
						divider: block.hasAttribute('data-trial-chapter-boundary'),
					})),
				);
			});
			await testInfo.attach('paste-profile', {
				body: JSON.stringify({ corpus, profile, tail: await readTail(), settledPages }),
				contentType: 'application/json',
			});
		}
	});
}

type PastePageGeometry = {
	width: number;
	height: number;
	padding: number;
	font?: { size: number; lineHeight: number };
};

async function useFixedPastePageGeometry(page: Page, geometry: PastePageGeometry) {
	await page.addInitScript(({ width, height, padding, font }) => {
		document.addEventListener(
			'DOMContentLoaded',
			() => {
				const style = document.createElement('style');
				const typography = font
					? `font-size: ${font.size}px; line-height: ${font.lineHeight}px;`
					: '';
				// Apply the same geometry to live and hidden views before the fixture opens.
				style.textContent = `[data-testid="project-page-viewport"] .prosemirror-page {
				width: ${width}px !important;
				height: ${height}px !important;
				padding: ${padding}px !important;
				${typography}
			}`;
				document.head.append(style);
			},
			{ once: true },
		);
	}, geometry);
}

function readPastePageLayout(editor: Locator) {
	return editor.evaluate((element) => {
		const pages = Array.from(element.querySelectorAll(':scope > .prosemirror-page'));
		const round = (value: number) => Math.round(value * 2) / 2;
		const selection = window.getSelection();
		const caret = selection?.getRangeAt(0);
		if (!caret?.collapsed || !element.contains(caret.startContainer)) {
			throw new Error('Expected a caret in the settled manuscript.');
		}
		const caretPage = pages.findIndex((page) => page.contains(caret.startContainer));
		const caretRect = caret.getBoundingClientRect();
		const caretPageRect = pages[caretPage].getBoundingClientRect();
		const layout = pages.map((page) => {
			const rect = page.getBoundingClientRect();
			const blocks = Array.from(page.children, (block) => {
				const bounds = block.getBoundingClientRect();
				return {
					tag: block.tagName,
					text: block.textContent,
					explicitBreak: block.classList.contains('prosemirror-page-end'),
					top: round(bounds.top - rect.top),
					bottom: round(bounds.bottom - rect.top),
				};
			});
			return { width: rect.width, height: rect.height, blocks };
		});
		return {
			caret: {
				page: caretPage,
				x: round(caretRect.left - caretPageRect.left),
				y: round(caretRect.top - caretPageRect.top),
			},
			pages: layout,
		};
	});
}

async function pasteAtFixedGeometry(
	page: Page,
	geometry: PastePageGeometry,
	local: boolean,
	omitTargetBreak: boolean,
	resize?: 'window' | { initialPageWidth: number },
) {
	const openingGeometry =
		typeof resize === 'object' ? { ...geometry, width: resize.initialPageWidth } : geometry;
	await useFixedPastePageGeometry(page, openingGeometry);
	const passage = 'The lantern still lights the harbor. ';
	const opening = passage.repeat(24).trimEnd();
	// Keep the late split and chapter breaks, but give narrow-page setup headroom
	// under the benchmark step cap when font metrics cause more wrapping.
	const nonTargetText = geometry.width === 220 ? passage.repeat(10).trimEnd() : opening;
	const { editor, outline, expected } = await openSplitParagraphTrial(page, 16, 15, opening, {
		pasteStage: local ? 'local' : undefined,
		profilePaste: true,
		omitTargetBreak,
		nonTargetText,
	});
	const firstPage = editor.locator(':scope > .prosemirror-page').first();
	await expect(firstPage).toHaveCSS('width', `${openingGeometry.width}px`);
	if (resize === 'window') {
		await page.setViewportSize({ width: 1000, height: 650 });
	} else if (resize) {
		const readReflow = await observeClipboardLayout(page, 'paste');
		await page.addStyleTag({
			content: `[data-testid="project-page-viewport"] .prosemirror-page { width: ${geometry.width}px !important; }`,
		});
		await expect
			.poll(async () => (await readReflow()) ?? {})
			.toMatchObject({ status: 'completed', from: 0 });
	}
	await expect(firstPage).toHaveCSS('width', `${geometry.width}px`);
	const split = await editor.evaluate((element) => {
		const [first, second] = element.querySelectorAll('p strong');
		if (!second || first.closest('.prosemirror-page') === second.closest('.prosemirror-page')) {
			throw new Error('Expected the late paragraph to cross an automatic page boundary.');
		}
		const at = first.textContent!.length;
		window.getSelection()!.setBaseAndExtent(second.firstChild!, 5, first.firstChild!, at - 5);
		document.addEventListener(
			'viewport-paste-profile',
			(event) => {
				if (event instanceof CustomEvent) {
					Reflect.set(window, 'fixedGeometryPasteProfile', event.detail);
				}
			},
			{ once: true },
		);
		return at;
	});
	const before = opening.slice(0, split - 5);
	const after = opening.slice(split + 5);
	const paste = { text: 'HARBOR CHECK', html: '<p><em>HARBOR CHECK</em></p>' };
	const readTail = await observeClipboardLayout(page, 'paste');
	await clipboardEvent(editor, 'paste', paste);
	await expect.poll(async () => (await readTail()) ?? {}).toMatchObject({ status: 'completed' });
	await expect(page.getByRole('alert')).toHaveCount(0);
	expect(await textBeforeBoldCaret(editor)).toBe(before + paste.text);
	const profile = await page.evaluate(() => Reflect.get(window, 'fixedGeometryPasteProfile'));
	if (local) {
		expect(profile.unmountedLeadingPages).toBeGreaterThan(0);
		expect(profile.unmountedBlocks).toBe(omitTargetBreak ? 0 : 1);
	} else {
		expect(profile.unmountedLeadingPages).toBe(0);
	}
	const layout = await readPastePageLayout(editor);
	const explicitBreaks = layout.pages.filter(({ blocks }) => blocks.at(-1)?.explicitBreak);
	expect(explicitBreaks).toHaveLength(omitTargetBreak ? 15 : 16);
	expect(
		layout.pages.every(
			({ width, height }) => width === geometry.width && height === geometry.height,
		),
	).toBe(true);
	await page.getByRole('button', { name: 'Record revision' }).click();
	await expect(page.getByTestId('git-trial-current')).toHaveText('Current: new3 · Saved: bbbb2222');
	const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
	expected[15].content[0] = {
		type: 'paragraph',
		content: [
			boldParagraph(before).content[0],
			{ type: 'text', text: paste.text, marks: [{ type: 'italic' }] },
			boldParagraph(after).content[0],
		],
	};
	expect(capture.outline).toEqual(outline);
	expect(capture.documents.map((body: string) => JSON.parse(body))).toEqual(expected);
	return { split, layout, leadingPages: profile.unmountedLeadingPages };
}

test('local Paste works at 220×250 with altered font metrics', async ({ page }) => {
	// These metrics can split the second setup insertion across an automatic page boundary.
	const geometry = { width: 220, height: 250, padding: 12, font: { size: 15, lineHeight: 19 } };
	await pasteAtFixedGeometry(page, geometry, true, false);
});

for (const change of ['window', 'page'] as const) {
	test(`local Paste matches fresh layout after changing the ${change} width`, async ({
		page,
		context,
	}, testInfo) => {
		const geometry = { width: 220, height: 250, padding: 12 };
		const fresh = await pasteAtFixedGeometry(page, geometry, true, false);
		const resizedPage = await context.newPage();
		const resize = change === 'window' ? 'window' : { initialPageWidth: 340 };
		const resized = await pasteAtFixedGeometry(resizedPage, geometry, true, false, resize);
		const freshFirstPage = fresh.layout.pages[0];
		const resizedFirstPage = resized.layout.pages[0];
		await testInfo.attach('paste-after-resize', {
			body: JSON.stringify({
				fresh: {
					split: fresh.split,
					pages: fresh.layout.pages.length,
					leading: fresh.leadingPages,
					firstPage: freshFirstPage,
				},
				resized: {
					split: resized.split,
					pages: resized.layout.pages.length,
					leading: resized.leadingPages,
					firstPage: resizedFirstPage,
				},
			}),
			contentType: 'application/json',
		});
		expect(resizedFirstPage).toEqual(freshFirstPage);
		expect(resized.split).toBe(fresh.split);
		expect(resized.layout).toEqual(fresh.layout);
	});
}

test('a page width change cancels pending Paste layout and keeps the accepted draft recordable', async ({
	page,
}) => {
	await useFixedPastePageGeometry(page, { width: 340, height: 250, padding: 12 });
	const opening = 'The lantern still lights the harbor. '.repeat(24).trimEnd();
	const { editor, outline, expected } = await openSplitParagraphTrial(page, 16, 15, opening, {
		pasteStage: 'local',
	});
	const split = await editor.evaluate((element) => {
		const [first, second] = element.querySelectorAll('p strong');
		const at = first.textContent!.length;
		window.getSelection()!.setBaseAndExtent(second.firstChild!, 5, first.firstChild!, at - 5);
		const outcomes: { status: string; from: number }[] = [];
		Reflect.set(window, 'geometryPasteOutcomes', outcomes);
		document.addEventListener('viewport-tail-settled', (event) => {
			if (event instanceof CustomEvent) {
				outcomes.push(event.detail);
			}
		});
		// Change the width after the first Paste has queued layout, but before that job runs.
		document.addEventListener(
			'paste',
			() => {
				const style = document.createElement('style');
				style.textContent =
					'[data-testid="project-page-viewport"] .prosemirror-page { width: 220px !important; }';
				document.head.append(style);
				const data = new DataTransfer();
				data.setData('text/plain', 'Must not be pasted');
				element.dispatchEvent(
					new ClipboardEvent('paste', { bubbles: true, cancelable: true, clipboardData: data }),
				);
			},
			{ once: true },
		);
		return at;
	});
	const paste = { text: 'HARBOR CHECK', html: '<p><em>HARBOR CHECK</em></p>' };
	await clipboardEvent(editor, 'paste', paste);
	await expect(page.getByRole('alert')).toHaveText('Wait for the new page layout before pasting.');
	const readOutcomes = () => page.evaluate(() => Reflect.get(window, 'geometryPasteOutcomes'));
	await expect
		.poll(readOutcomes)
		.toEqual([
			expect.objectContaining({ status: 'cancelled', from: expect.any(Number) }),
			expect.objectContaining({ status: 'completed', from: 0 }),
		]);
	const [cancelled] = await readOutcomes();
	expect(cancelled.from).toBeGreaterThan(0);
	await expect(editor).not.toContainText('Must not be pasted');
	await page.getByRole('button', { name: 'Record revision' }).click();
	await expect(page.getByTestId('git-trial-current')).toHaveText('Current: new3 · Saved: bbbb2222');
	const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
	expected[15].content[0] = {
		type: 'paragraph',
		content: [
			boldParagraph(opening.slice(0, split - 5)).content[0],
			{ type: 'text', text: paste.text, marks: [{ type: 'italic' }] },
			boldParagraph(opening.slice(split + 5)).content[0],
		],
	};
	expect(capture.outline).toEqual(outline);
	expect(capture.documents.map((body: string) => JSON.parse(body))).toEqual(expected);
});

for (const { geometry, omitTargetBreak } of [
	{ geometry: { width: 220, height: 250, padding: 12 }, omitTargetBreak: false },
	{ geometry: { width: 300, height: 210, padding: 18 }, omitTargetBreak: false },
	{ geometry: { width: 340, height: 260, padding: 24 }, omitTargetBreak: true },
]) {
	const { width, height, padding } = geometry;
	test(`local Paste matches full staging at ${width}×${height} with ${padding}px page padding`, async ({
		page,
		context,
	}, testInfo) => {
		const full = await pasteAtFixedGeometry(page, geometry, false, omitTargetBreak);
		const localPage = await context.newPage();
		const local = await pasteAtFixedGeometry(localPage, geometry, true, omitTargetBreak);
		expect(local.split).toBe(full.split);
		expect(local.layout).toEqual(full.layout);
		await testInfo.attach('fixed-page-paste-comparison', {
			body: JSON.stringify({
				geometry,
				omitTargetBreak,
				pages: local.layout.pages.length,
				caret: local.layout.caret,
				leadingPages: local.leadingPages,
			}),
			contentType: 'application/json',
		});
	});
}

test('continuous clipboard copies and cuts across one chapter divider and pastes plain text at the caret', async ({
	page,
}) => {
	const pageEnd = { type: 'pageEnd' };
	const tail = clipboardParagraph('After the explicit break.');
	await installBranchingHistory(page, {
		...sample,
		documents: [
			clipboardChapter([clipboardParagraph('First.')]),
			clipboardChapter([clipboardParagraph('Second.'), pageEnd, tail]),
		],
	});
	await page.goto('/?case=git-history-workspace&contiguous=1');
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	await expect(editor.getByText('Second.', { exact: true })).toBeVisible();
	await editor.focus();
	await editor.evaluate((element) => {
		const [first, second] = element.querySelectorAll('p');
		window
			.getSelection()!
			.setBaseAndExtent(first.firstChild!, 0, second.firstChild!, second.textContent!.length);
	});
	const copy = await clipboardEvent(editor, 'copy');
	expect(copy.text).toBe('First.\n\nSecond.');
	expect(copy.html).not.toContain('data-trial-chapter-boundary');
	await expect(editor.locator('[data-trial-chapter-boundary]')).toHaveCount(1);
	const cut = await clipboardEvent(editor, 'cut');
	expect(cut).toEqual(copy);
	expect(cut.html).not.toContain('data-trial-chapter-boundary');
	const outline = page.getByRole('navigation', { name: 'Project outline' });
	await expect(outline.getByRole('button', { name: 'Chapter 2' })).toHaveCount(0);
	await expect(editor).not.toContainText('First.');
	await clipboardEvent(editor, 'paste', { text: 'Replacement.', html: '' });
	await expect(editor).toContainText('Replacement.');
	await page.getByRole('button', { name: 'Record revision' }).click();
	await expect(page.getByTestId('git-trial-current')).toContainText('Current: bbbb2222');
	const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
	expect(capture.outline).toEqual([sample.outline[0]]);
	expect(JSON.parse(capture.documents[0])).toEqual({
		type: 'doc',
		content: [clipboardParagraph('Replacement.'), pageEnd, tail],
	});
	await page.getByRole('button', { name: 'Undo revision' }).click();
	await expect(outline.getByRole('button', { name: 'Chapter 2' })).toBeVisible();
	await expect(editor).toContainText('First.');
	await expect(editor).toContainText('Second.');
});

for (const edit of ['delete', 'replace'] as const) {
	test(`copying a chapter heading leaves the same range safe to ${edit}`, async ({ page }) => {
		const heading = {
			type: 'heading',
			attrs: { level: 2 },
			content: [{ type: 'text', text: 'Chapter heading' }],
		};
		const pageEnd = { type: 'pageEnd' };
		const tail = clipboardParagraph('Keep the text after the explicit break.');
		const documents = [
			clipboardChapter([clipboardParagraph('First.')]),
			clipboardChapter([heading, clipboardParagraph('Second.'), pageEnd, tail]),
		];
		await installBranchingHistory(page, { ...sample, documents });
		await page.goto(
			'/?case=git-history-workspace&contiguous=1&scale=2&switch=viewport-restart&manualClipboard=1',
		);
		await expect(page.getByTestId('manual-clipboard-status')).toContainText(
			'Select the sample text',
		);
		const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
		await editor.focus();
		await editor.evaluate((element) => {
			const [first, second] = element.querySelectorAll('p');
			window
				.getSelection()!
				.setBaseAndExtent(second.firstChild!, second.textContent!.length, first.firstChild!, 0);
		});
		const copied = await clipboardEvent(editor, 'copy');
		expect(copied.text).toBe('First.\n\nChapter heading\n\nSecond.');
		expect(copied.html).toContain('<h2>Chapter heading</h2>');
		await expect(page.getByRole('alert')).toHaveCount(0);
		await expect(editor.locator('[data-trial-chapter-boundary]')).toHaveCount(1);
		const current = page.getByTestId('git-trial-current');
		await expect(current).toHaveText('Current: aaaa1111 · Saved: aaaa1111');
		const replacement = 'Joined.';
		if (edit === 'replace') {
			await page.keyboard.insertText(replacement);
		} else {
			await page.keyboard.press('Delete');
		}
		await expect(editor.locator('[data-trial-chapter-boundary]')).toHaveCount(0);
		await expect(page.getByRole('alert')).toHaveCount(0);
		await page.getByRole('button', { name: 'Record revision' }).click();
		await expect(current).toHaveText('Current: bbbb2222 · Saved: aaaa1111');
		const snapshot = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
		const paragraph = edit === 'replace' ? clipboardParagraph(replacement) : { type: 'paragraph' };
		expect(snapshot.outline).toEqual([sample.outline[0]]);
		expect(snapshot.documents.map((body: string) => JSON.parse(body))).toEqual([
			JSON.parse(clipboardChapter([paragraph, pageEnd, tail])),
		]);
	});
}

test('clipboard round trip across a chapter divider preserves a formatted heading but not the divider', async ({
	page,
}) => {
	const heading = {
		type: 'heading',
		attrs: { level: 3 },
		content: [
			{ type: 'text', text: 'Chapter heading', marks: [{ type: 'bold' }, { type: 'italic' }] },
		],
	};
	const pageEnd = { type: 'pageEnd' };
	const tail = clipboardParagraph('Keep the text after the explicit break.');
	const documents = [
		clipboardChapter([clipboardParagraph('Before left.')]),
		clipboardChapter([heading, clipboardParagraph('Right stays.'), pageEnd, tail]),
	];
	await installBranchingHistory(page, { ...sample, documents });
	await page.goto(
		'/?case=git-history-workspace&contiguous=1&scale=2&switch=viewport-restart&manualClipboard=1',
	);
	const status = page.getByTestId('manual-clipboard-status');
	await expect(status).toContainText('Select the sample text');
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	const divider = editor.locator('[data-trial-chapter-boundary]');
	const current = page.getByTestId('git-trial-current');
	const record = page.getByRole('button', { name: 'Record revision' });
	const undo = page.getByRole('button', { name: 'Undo revision' });
	await page.getByRole('button', { name: 'Select across chapter divider' }).click();
	const plain = 'left.\n\nChapter heading\n\nRight';
	await expect(status).toContainText(`Expected clipboard text: ${JSON.stringify(plain)}`);
	const copied = await clipboardEvent(editor, 'copy');
	expect(copied.text).toBe(plain);
	expect(copied.html).toContain('<h3><em><strong>Chapter heading</strong></em></h3>');
	expect(copied.html).not.toContain('data-trial-chapter-boundary');
	expect(copied.html).not.toContain('prosemirror-page');
	await expect(divider).toHaveCount(1);
	await expect(current).toHaveText('Current: aaaa1111 · Saved: aaaa1111');

	const cut = await clipboardEvent(editor, 'cut');
	expect(cut).toEqual(copied);
	await expect(divider).toHaveCount(0);
	await expect(editor.getByRole('heading', { name: 'Chapter heading' })).toHaveCount(0);
	await expect(page.getByRole('alert')).toHaveCount(0);
	await record.click();
	await expect(current).toHaveText('Current: bbbb2222 · Saved: aaaa1111');
	const readCapture = () => page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
	const deletion = await readCapture();
	expect(deletion.outline).toEqual([sample.outline[0]]);
	expect(deletion.documents.map((body: string) => JSON.parse(body))).toEqual([
		JSON.parse(clipboardChapter([clipboardParagraph('Before  stays.'), pageEnd, tail])),
	]);

	await editor.focus();
	await clipboardEvent(editor, 'paste', cut);
	await expect(editor.locator('h3 em strong')).toHaveText('Chapter heading');
	await expect(divider).toHaveCount(0);
	await expect(page.getByRole('alert')).toHaveCount(0);
	await record.click();
	await expect(current).toHaveText('Current: cccc3333 · Saved: aaaa1111');
	const pasted = await readCapture();
	expect(pasted.outline).toEqual([sample.outline[0]]);
	expect(pasted.documents.map((body: string) => JSON.parse(body))).toEqual([
		JSON.parse(
			clipboardChapter([
				clipboardParagraph('Before left.'),
				heading,
				clipboardParagraph('Right stays.'),
				pageEnd,
				tail,
			]),
		),
	]);
	await undo.click();
	await expect(current).toHaveText('Current: bbbb2222 · Saved: aaaa1111');
	await undo.click();
	await expect(current).toHaveText('Current: aaaa1111 · Saved: aaaa1111');
	await expect(divider).toHaveCount(1);
	await expect(editor.locator('h3 em strong')).toHaveText('Chapter heading');

	await page.getByRole('button', { name: 'Select across chapter divider' }).click();
	await clipboardEvent(editor, 'paste', copied);
	await expect(divider).toHaveCount(0);
	await expect(page.getByRole('alert')).toHaveCount(0);
	await record.click();
	await expect(current).toHaveText('Current: new3 · Saved: aaaa1111');
	const replaced = await readCapture();
	expect(replaced.outline).toEqual(pasted.outline);
	expect(replaced.documents).toEqual(pasted.documents);
});

async function openCompositionCopy(page: Page): Promise<Locator> {
	await installBranchingHistory(page, {
		...sample,
		documents: [
			clipboardChapter([clipboardParagraph('First.')]),
			clipboardChapter([clipboardParagraph('Second.')]),
		],
	});
	await page.goto('/?case=git-history-workspace&contiguous=1');
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	const editor = page.getByTestId('git-editable-chapter').locator('.ProseMirror');
	await expect(editor).toContainText('First.');
	return editor;
}

async function simulatedCompositionText(
	editor: Locator,
	value: string,
	baseline: string,
	phase: 'update' | 'clear' | 'confirm' = 'update',
) {
	await editor.evaluate(
		(element, { value, baseline, phase }) => {
			const inputType =
				phase === 'clear'
					? 'deleteCompositionText'
					: phase === 'confirm'
						? 'insertFromComposition'
						: 'insertCompositionText';
			const init = { bubbles: true, inputType, data: value, isComposing: phase === 'update' };
			const before = new InputEvent('beforeinput', { ...init, cancelable: true });
			// Chromium does not expose the WebKit confirmation event name from its constructor.
			if (before.inputType !== inputType) {
				Object.defineProperty(before, 'inputType', { value: inputType });
			}
			if (!element.dispatchEvent(before)) {
				throw new Error('The editor blocked the composition event.');
			}
			const text = element.querySelector('p')!.firstChild!;
			text.textContent = value + baseline;
			window.getSelection()!.collapse(text, value.length);
			element.dispatchEvent(new InputEvent('input', init));
		},
		{ value, baseline, phase },
	);
}

async function beginComposition(editor: Locator) {
	await editor.evaluate((element) => {
		element.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
	});
}

async function endComposition(editor: Locator, text: string, record?: Locator) {
	const button = await record?.elementHandle();
	await editor.evaluate(
		(element, { data, button }) => {
			element.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data }));
			(button as HTMLButtonElement | undefined)?.click();
		},
		{ data: text, button },
	);
}

test('continuous composition blocks revision changes, records confirmation once, and restores cancellation', async ({
	page,
}) => {
	const editor = await openCompositionCopy(page);
	const pointer = page.getByTestId('git-trial-current');
	const record = page.getByRole('button', { name: 'Record revision' });
	const outline = page.getByRole('navigation', { name: 'Project outline' });
	const composing = page.getByText('Text composition in progress.');
	await page.getByRole('textbox', { name: 'Outline title' }).fill('Before input');
	await record.click();
	await expect(pointer).toContainText('Current: bbbb2222');
	await outline.getByRole('button', { name: 'Chapter 1' }).click();
	await beginComposition(editor);
	await simulatedCompositionText(editor, 'にほ', 'First.');
	await expect(composing).toBeVisible();
	await expect(editor).toContainText('にほFirst.');
	const visit = page.locator('[data-revision="aaaa1111"]').getByRole('button');
	for (const action of [
		record,
		page.getByRole('button', { name: 'Save revision' }),
		visit,
		outline.getByRole('button', { name: 'Chapter 2' }),
	]) {
		// A real pointer click may confirm or cancel the candidate on blur.
		await action.evaluate((button) => (button as HTMLButtonElement).click());
		await expect(page.getByRole('alert')).toContainText('Finish composing text');
		await expect(pointer).toHaveText('Current: bbbb2222 · Saved: aaaa1111');
	}
	await simulatedCompositionText(editor, '', 'First.', 'clear');
	await simulatedCompositionText(editor, '日本語', 'First.', 'confirm');
	await endComposition(editor, '日本語', record);
	await expect(composing).toHaveCount(0);
	await expect(pointer).toHaveText('Current: bbbb2222 · Saved: aaaa1111');
	await expect(editor).toContainText('日本語First.');
	await record.click();
	await expect(pointer).toHaveText('Current: cccc3333 · Saved: aaaa1111');
	const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
	expect(JSON.parse(capture.documents[0])).toEqual(
		JSON.parse(clipboardChapter([clipboardParagraph('日本語First.')])),
	);

	await outline.getByRole('button', { name: 'Chapter 1' }).click();
	await beginComposition(editor);
	await simulatedCompositionText(editor, '取り消し', '日本語First.');
	await expect(editor).toContainText('取り消し日本語First.');
	await endComposition(editor, '');
	await expect(composing).toHaveCount(0);
	await expect(editor).not.toContainText('取り消し');
	await beginComposition(editor);
	await simulatedCompositionText(editor, '暫定', '日本語First.');
	await endComposition(editor, '別');
	await expect(page.getByRole('alert')).toContainText('could not verify the confirmed text');
	await expect(editor).not.toContainText('暫定');
	await page.getByRole('button', { name: 'Save revision' }).click();
	await expect(pointer).toHaveText('Current: cccc3333 · Saved: cccc3333');
	await visit.click();
	await expect(editor).not.toContainText('日本語');
	await page.getByRole('button', { name: 'Reopen saved revision' }).click();
	await expect(editor).toContainText('日本語First.');
	await expect(editor).not.toContainText('取り消し');
});

test('continuous composition accepts Chromium IME input without inserting it twice', async ({
	page,
	browserName,
}) => {
	test.skip(browserName !== 'chromium', 'Chromium DevTools input is only available in Chromium.');
	const editor = await openCompositionCopy(page);
	await page
		.getByRole('navigation', { name: 'Project outline' })
		.getByRole('button', { name: 'Chapter 1' })
		.click();
	const input = await page.context().newCDPSession(page);
	await input.send('Input.imeSetComposition', { text: 'にほ', selectionStart: 2, selectionEnd: 2 });
	await expect(page.getByText('Text composition in progress.')).toBeVisible();
	await expect(editor).toContainText('にほFirst.');
	await input.send('Input.insertText', { text: '日本語' });
	await expect(page.getByText('Text composition in progress.')).toHaveCount(0);
	await expect(editor.locator('p').first()).toHaveText('日本語First.');
	await page.getByRole('button', { name: 'Record revision' }).click();
	await expect(page.getByTestId('git-trial-current')).toContainText('Current: bbbb2222');
	const capture = await page.evaluate(() => Reflect.get(window, 'recordedTrialSnapshot'));
	expect(JSON.parse(capture.documents[0])).toEqual(
		JSON.parse(clipboardChapter([clipboardParagraph('日本語First.')])),
	);

	await page
		.getByRole('navigation', { name: 'Project outline' })
		.getByRole('button', { name: 'Chapter 1' })
		.click();
	for (let step = 0; step < 3; step++) {
		await page.keyboard.press('Shift+ArrowRight');
	}
	await expect.poll(() => page.evaluate(() => window.getSelection()?.toString())).toBe('日本語');
	await input.send('Input.imeSetComposition', { text: '仮', selectionStart: 1, selectionEnd: 1 });
	await expect(page.getByText('Text composition in progress.')).toBeVisible();
	await input.send('Input.imeSetComposition', { text: '', selectionStart: 0, selectionEnd: 0 });
	await expect(page.getByText('Text composition in progress.')).toHaveCount(0);
	await expect(editor.locator('p').first()).toHaveText('日本語First.');
});

test('the project copy preserves chapter identities and refuses an unverified visible draft', async ({
	page,
}) => {
	const source = {
		title: 'Existing project',
		outline: [...sample.outline, { id: '3', title: 'Chapter 3' }],
		documents: [
			...sample.documents,
			chapterBody('yard', 'Third chapter after the explicit break.'),
		],
	};
	await page.addInitScript((original) => {
		let current = original;
		let active = 'original';
		const revisions = [{ id: active, parent: null as string | null, title: original.title }];
		function state() {
			return {
				active,
				saved: 'original',
				parent: active === 'original' ? null : 'original',
				snapshot: current,
				revisions,
			};
		}
		function invoke(
			command: string,
			args?: { request: { kind: string; base: string } & typeof original },
		) {
			if (command === 'manuscript_history_copy_project') {
				return Promise.resolve(state());
			}
			const request = args?.request;
			if (
				command !== 'manuscript_history_trial' ||
				request?.kind !== 'record' ||
				request.base !== active
			) {
				throw new Error('Unexpected native command.');
			}
			Reflect.set(window, 'lastHistoryCopyCapture', request);
			const { title, outline, documents } = request;
			current = { title, outline, documents };
			const parent = active;
			active = 'snapshot';
			revisions.push({ id: active, parent, title });
			return Promise.resolve(state());
		}
		Reflect.set(window, '__TAURI_INTERNALS__', { invoke });
	}, source);
	await page.goto('/?case=git-history-trial&copy=1');
	await page.getByRole('button', { name: 'Choose saved WIDE project…' }).click();
	await expect(page.getByText('Current: original · Saved: original')).toBeVisible();
	const editor = page.locator('.ProseMirror');
	await page.getByRole('button', { name: 'Select across marked boundary' }).click();
	await page.keyboard.insertText('X');
	await expect(editor).toContainText('X');
	await page.getByRole('textbox', { name: 'Chapter title' }).fill('Renamed');
	await page.getByRole('button', { name: 'Move chapter down' }).click();
	const record = page.getByRole('button', { name: 'Record revision' });
	await record.click();
	await expect(page.getByText('Current: snapshot · Saved: original')).toBeVisible();
	const capture = await page.evaluate(() => Reflect.get(window, 'lastHistoryCopyCapture'));
	expect(capture.outline).toEqual([
		source.outline[1],
		{ id: '1', title: 'Renamed' },
		source.outline[2],
	]);
	expect(capture.documents[0]).toBe(source.documents[1]);
	expect(capture.documents[1]).toContain('X');
	expect(capture.documents[2]).toBe(source.documents[2]);

	await editor
		.getByRole('heading')
		.first()
		.evaluate((heading) => heading.append(' UNVERIFIED'));
	await page.evaluate(
		() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
	);
	await record.click();
	await expect(page.getByRole('alert')).toContainText(
		'The draft was left in place and no revision was written.',
	);
	await expect(editor).toContainText('UNVERIFIED');
	expect(await page.evaluate(() => Reflect.get(window, 'lastHistoryCopyCapture'))).toEqual(capture);
});
