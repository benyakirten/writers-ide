import { expect, test, type Locator, type Page } from '@playwright/test';

const createCommand = 'project_save_trial_create';
const openCommand = 'project_save_trial_open';
const saveCommand = 'project_save_trial_manual_save';
const checkCommand = 'project_save_trial_manual_check_save';
const createLabel = 'Create Sample Project';
const openLabel = 'Open Sample Project';
const saveLabel = 'Save Sample Project';
const busyMessage = 'Project is already open for editing.';
const seedOrder = ['chapter-five', 'chapter-six'];
const movedOrder = ['chapter-six', 'chapter-five'];
const seedHeading = 'Harbor approach';

function chapterFive(heading: string) {
	return {
		type: 'doc',
		content: [
			{ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: heading }] },
			{
				type: 'paragraph',
				content: [{ type: 'text', text: 'The harbor lights came into view just before dawn.' }],
			},
			{ type: 'pageEnd' },
			{ type: 'paragraph', content: [{ type: 'text', text: 'The next passage starts here.' }] },
		],
	};
}

function chapterSix(paragraph = 'The crew tied up before breakfast.') {
	return {
		type: 'doc',
		content: [
			{ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'At the quay' }] },
			{ type: 'paragraph', content: [{ type: 'text', text: paragraph }] },
		],
	};
}

function projectDto(revision: number, order: string[], heading: string, sixthParagraph?: string) {
	return {
		revision,
		outline: JSON.stringify(order),
		chapterFive: JSON.stringify(chapterFive(heading)),
		chapterSix: JSON.stringify(chapterSix(sixthParagraph)),
	};
}

type InvokeCall = { command: string; args: unknown };
type InvokeReply = { result: ReturnType<typeof projectDto> | number | null } | { error: string };

interface HandleInvoke {
	(call: InvokeCall): InvokeReply | Promise<InvokeReply>;
}

async function mockNativeTrial(page: Page, handle: HandleInvoke): Promise<InvokeCall[]> {
	const calls: InvokeCall[] = [];
	await page.exposeFunction('invokeProjectWorkspaceManual', (call: InvokeCall) => {
		calls.push(call);
		return handle(call);
	});
	await page.addInitScript(() => {
		async function invoke(command: string, args: unknown) {
			const handle = Reflect.get(window, 'invokeProjectWorkspaceManual') as HandleInvoke;
			const reply = await handle({ command, args });
			if ('error' in reply) {
				throw reply.error;
			}
			return reply.result;
		}
		Object.defineProperties(window, {
			__writersIdeProjectSaveTrial: { value: true },
			__writersIdeProjectManualTrial: { value: true },
			__TAURI_INTERNALS__: { value: { invoke } },
		});
	});
	return calls;
}

function projectControls(page: Page) {
	const workspace = page.getByRole('region', { name: 'Sample project', exact: true });
	const order = workspace.getByRole('list', { name: 'Chapter order', exact: true });
	const preview = workspace.getByRole('region', { name: 'Page preview', exact: true });
	return {
		create: page.getByRole('button', { name: createLabel, exact: true }),
		open: page.getByRole('button', { name: openLabel, exact: true }),
		save: page.getByRole('button', { name: saveLabel, exact: true }),
		draft: workspace.getByRole('textbox', { name: 'Edit Chapter Five', exact: true }),
		move: workspace.getByRole('button', {
			name: 'Move Chapter Six before Chapter Five',
			exact: true,
		}),
		chapters: order.getByRole('listitem'),
		preview: preview.locator('.ProseMirror'),
	};
}

async function prependText(page: Page, draft: Locator, text: string) {
	await draft.locator('h2').click({ position: { x: 1, y: 8 } });
	await page.keyboard.insertText(text);
}

async function expectPreview(preview: Locator, heading: string) {
	await expect(preview).toHaveAttribute('contenteditable', 'false');
	await expect(preview.getByRole('heading', { name: heading, exact: true })).toBeVisible();
	const pages = preview.locator('.prosemirror-page');
	await expect(pages).toHaveCount(2);
	await expect(pages.last()).toContainText('The next passage starts here.');
}

function expectProjectCall(
	call: InvokeCall,
	command: string,
	{ outline, chapterFive, chapterSix }: ReturnType<typeof projectDto>,
	revisions: { baseRevision: number; revision: number } | Record<string, never> = {},
) {
	expect(call).toEqual({
		command,
		args: {
			...revisions,
			...(command === saveCommand && { attempt: expect.any(String) }),
			outline: expect.any(String),
			chapterFive: expect.any(String),
			chapterSix: expect.any(String),
		},
	});
	const args = call.args as { outline: string; chapterFive: string; chapterSix: string };
	expect(JSON.parse(args.outline)).toEqual(JSON.parse(outline));
	expect(JSON.parse(args.chapterFive)).toEqual(JSON.parse(chapterFive));
	expect(JSON.parse(args.chapterSix)).toEqual(JSON.parse(chapterSix));
}

test('checks a lost SQLite save reply without acknowledging edits made during Save', async ({
	page,
}) => {
	const seed = projectDto(0, seedOrder, seedHeading);
	const firstWrite = Promise.withResolvers<void>();
	let saves = 0;
	const calls = await mockNativeTrial(page, async ({ command }) => {
		if (command === createCommand) {
			return { result: seed };
		}
		if (command === saveCommand) {
			saves++;
			if (saves === 1) {
				await firstWrite.promise;
				return { error: 'Save reply was lost.' };
			}
			return { result: 3 };
		}
		if (command === checkCommand) {
			return { result: 2 };
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { create, draft, move, chapters, save, preview } = projectControls(page);
	await page.goto('/');
	await expect(create).toBeEnabled();
	await expect(draft).toHaveCount(0);
	expect(calls).toEqual([]);
	await create.click();
	await expect(draft).toBeEditable();
	await expect(draft.locator('h2')).toHaveText(seedHeading);
	await expect(chapters).toHaveText(['Chapter Five', 'Chapter Six']);
	await expect(
		page.getByText('Project revision 0 has no pending edits.', { exact: true }),
	).toBeVisible();
	await expectPreview(preview, seedHeading);
	expect(calls).toHaveLength(1);
	expectProjectCall(calls[0], createCommand, seed);

	const editedHeading = `New ${seedHeading}`;
	await prependText(page, draft, 'New ');
	await expect(page.getByText('Project revision 1 is pending.', { exact: true })).toBeVisible();
	await move.click();
	await expect(chapters).toHaveText(['Chapter Six', 'Chapter Five']);
	await expect(page.getByText('Project revision 2 is pending.', { exact: true })).toBeVisible();
	await expect(draft.locator('h2')).toHaveText(editedHeading);
	expect(calls).toHaveLength(1);

	const laterHeading = `Later ${editedHeading}`;
	try {
		await save.click();
		await expect.poll(() => calls.length).toBe(2);
		expectProjectCall(calls[1], saveCommand, projectDto(2, movedOrder, editedHeading), {
			baseRevision: 0,
			revision: 2,
		});
		await expect(draft).toBeEditable();
		await prependText(page, draft, 'Later ');
		await expect(draft.locator('h2')).toHaveText(laterHeading);
		await expect(page.getByText('Project revision 3 is pending.', { exact: true })).toBeVisible();
		await expectPreview(preview, laterHeading);
	} finally {
		firstWrite.resolve();
	}

	const check = page.getByRole('button', { name: 'Check Save', exact: true });
	await expect(check).toBeEnabled();
	await expect(save).toBeDisabled();
	await check.click();
	await expect(page.getByText('Saved project revision 2.', { exact: true })).toBeVisible();
	const { attempt } = calls[1].args as { attempt: string };
	expect(calls[2]).toEqual({ command: checkCommand, args: { attempt, baseRevision: 0 } });
	await expect(save).toBeEnabled();
	await expect(page.getByText('Project revision 3 is pending.', { exact: true })).toBeVisible();
	await expect(draft.locator('h2')).toHaveText(laterHeading);
	await save.click();
	await expect(
		page.getByText('Project revision 3 has no pending edits.', { exact: true }),
	).toBeVisible();
	await expect(draft).toBeEditable();
	expect(calls).toHaveLength(4);
	expectProjectCall(calls[3], saveCommand, projectDto(3, movedOrder, laterHeading), {
		baseRevision: 2,
		revision: 3,
	});
});

test('opens the saved revision and restores both authored content and chapter order from IPC', async ({
	page,
}) => {
	const savedHeading = 'Saved tide notes';
	const savedSixth = 'The crew stayed offshore until noon.';
	const saved = projectDto(17, movedOrder, savedHeading, savedSixth);
	const calls = await mockNativeTrial(page, ({ command }) => {
		if (command === openCommand) {
			return { result: saved };
		}
		if (command === saveCommand) {
			return { result: 18 };
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { open, draft, chapters, preview, save } = projectControls(page);
	await page.goto('/');
	await open.click();
	await expect(draft).toBeEditable();
	await expect(draft.locator('h2')).toHaveText(savedHeading);
	await expect(chapters).toHaveText(['Chapter Six', 'Chapter Five']);
	await expect(
		page.getByText('Project revision 17 has no pending edits.', { exact: true }),
	).toBeVisible();
	await expectPreview(preview, savedHeading);
	expect(calls).toEqual([{ command: openCommand, args: {} }]);

	await prependText(page, draft, 'Revised ');
	await expect(page.getByText('Project revision 18 is pending.', { exact: true })).toBeVisible();
	await save.click();
	await expect(
		page.getByText('Project revision 18 has no pending edits.', { exact: true }),
	).toBeVisible();
	expect(calls).toHaveLength(2);
	const expected = projectDto(18, movedOrder, `Revised ${savedHeading}`, savedSixth);
	expectProjectCall(calls[1], saveCommand, expected, { baseRevision: 17, revision: 18 });
});

for (const unrelated of [false, true]) {
	test(`checks a refused SQLite save ${unrelated ? 'without adopting an unrelated revision' : 'before retrying'}`, async ({
		page,
	}) => {
		const seed = projectDto(0, seedOrder, seedHeading);
		let saves = 0;
		const calls = await mockNativeTrial(page, ({ command }) => {
			if (command === createCommand) {
				return { result: seed };
			}
			if (command === saveCommand) {
				saves++;
				return saves === 1 ? { error: 'Save was refused.' } : { result: 2 };
			}
			if (command === checkCommand) {
				return unrelated ? { error: 'The saved project changed.' } : { result: null };
			}
			return { error: `Unexpected Tauri command: ${command}` };
		});
		const { create, draft, save } = projectControls(page);
		const check = page.getByRole('button', { name: 'Check Save', exact: true });
		await page.goto('/');
		await create.click();
		await expect(draft).toBeEditable();
		await prependText(page, draft, 'Captured ');
		await save.click();
		await expect(check).toBeEnabled();
		await expect(save).toBeDisabled();
		await prependText(page, draft, 'Later ');
		await check.click();
		if (unrelated) {
			await expect(page.getByRole('alert')).toContainText('The saved project changed.');
			await expect(save).toBeDisabled();
			await expect(draft.locator('h2')).toHaveText(`Later Captured ${seedHeading}`);
		} else {
			await expect(save).toBeEnabled();
		}
		expect(calls.map(({ command }) => command)).toEqual([createCommand, saveCommand, checkCommand]);
		if (!unrelated) {
			await save.click();
			await expect(page.getByText('Saved project revision 2.', { exact: true })).toBeVisible();
			const expected = projectDto(2, seedOrder, `Later Captured ${seedHeading}`);
			expectProjectCall(calls[3], saveCommand, expected, { baseRevision: 0, revision: 2 });
		}
	});
}

test('returns to the controls after picker cancellation and reports native writer refusal', async ({
	page,
}) => {
	let opens = 0;
	const calls = await mockNativeTrial(page, ({ command }) => {
		if (command === createCommand) {
			return { result: null };
		}
		if (command === openCommand) {
			opens++;
			return opens === 1 ? { result: null } : { error: busyMessage };
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { create, open, save, draft } = projectControls(page);
	await page.goto('/');

	async function expectPickerCancelled() {
		await expect(create).toBeEnabled();
		await expect(open).toBeEnabled();
		await expect(draft).toHaveCount(0);
		await expect(save).toHaveCount(0);
		await expect(page.getByRole('alert')).toHaveCount(0);
	}

	await create.click();
	await expect.poll(() => calls.length).toBe(1);
	await expectPickerCancelled();
	await open.click();
	await expect.poll(() => calls.length).toBe(2);
	await expectPickerCancelled();
	await open.click();
	const alert = page.getByRole('alert').filter({ hasText: busyMessage });
	await expect(alert).toBeVisible();
	await expect(alert).toHaveText(busyMessage);
	await expect(draft).toHaveCount(0);
	await expect(save).toHaveCount(0);
	expect(calls.slice(1)).toEqual([
		{ command: openCommand, args: {} },
		{ command: openCommand, args: {} },
	]);
});
