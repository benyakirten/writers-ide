import { expect, test, type Locator, type Page } from '@playwright/test';
import type { GitInspection } from '../src/lib/editor/project-workspace-trial/git-inspection';

const openCommand = 'project_save_trial_git_open';
const saveCommand = 'project_save_trial_git_save';
const checkCommand = 'project_save_trial_git_check_save';
const copyCommand = 'project_save_trial_git_copy';
const recoverCommand = 'project_save_trial_git_recover';
const freshCopyCommand = 'project_save_trial_git_copy_without_history';
const freshCopyLabel = 'Create Editable Copy Without History';
const recoverySuccess = 'Editable recovery project created.';
const initialCommit = '0123456789abcdef0123456789abcdef01234567';
const firstCommit = '123456789abcdef0123456789abcdef012345678';
const secondCommit = '23456789abcdef0123456789abcdef0123456789';
const pendingMessage = 'This project has pending edits.';
const cleanMessage = 'There are no pending edits.';
const refreshWarning = 'Saved, but the visible files are out of date.';
const indexWarning = 'Saved, but the Git staging index is out of date.';
const stagingRefusal =
	'The Git staging index differs from the saved revision. Nothing was replaced.';
const dirtyRefusal =
	'Cannot open the Git sample for editing: Visible Git sample files differ from the saved revision. Nothing was replaced.';
const seedHeading = 'Harbor approach';
const originalOrder = ['chapter-five', 'chapter-six'];
const movedOrder = ['chapter-six', 'chapter-five'];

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

const chapterSix = {
	type: 'doc',
	content: [
		{ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'At the quay' }] },
		{
			type: 'paragraph',
			content: [{ type: 'text', text: 'The crew tied up before breakfast.' }],
		},
	],
};

type OpenReport = Pick<GitInspection, 'commit' | 'differences' | 'recovery'> & {
	outline: string;
	chapterFive: string;
	chapterSix: string;
};

const savedRevision: OpenReport = {
	commit: initialCommit,
	outline: JSON.stringify(originalOrder),
	chapterFive: JSON.stringify(chapterFive(seedHeading)),
	chapterSix: JSON.stringify(chapterSix),
	differences: [],
};

type SaveReceipt = { commit: string; visibleFilesCurrent: boolean; indexCurrent: boolean };
type InvokeCall = { command: string; args: unknown };
type InvokeReply = { result: OpenReport | SaveReceipt | boolean | null } | { error: string };

interface HandleInvoke {
	(call: InvokeCall): InvokeReply | Promise<InvokeReply>;
}

async function mockNativeTrial(
	page: Page,
	handle: HandleInvoke,
	mode: 'edit' | 'inspect' = 'edit',
): Promise<InvokeCall[]> {
	const calls: InvokeCall[] = [];
	await page.exposeFunction('invokeProjectWorkspaceGitEdit', (call: InvokeCall) => {
		calls.push(call);
		return handle(call);
	});
	await page.addInitScript((mode) => {
		async function invoke(command: string, args: unknown) {
			const handle = Reflect.get(window, 'invokeProjectWorkspaceGitEdit') as HandleInvoke;
			const reply = await handle({ command, args });
			if ('error' in reply) {
				throw reply.error;
			}
			return reply.result;
		}
		Object.defineProperties(window, {
			__writersIdeProjectSaveTrial: { value: true },
			__writersIdeGitEditTrial: { value: mode === 'edit' },
			__writersIdeGitInspectTrial: { value: mode === 'inspect' },
			__TAURI_INTERNALS__: { value: { invoke } },
		});
	}, mode);
	return calls;
}

function gitControls(page: Page) {
	const workspace = page.getByRole('region', { name: 'Sample project', exact: true });
	const authored = workspace.getByRole('region', { name: 'Authored chapter', exact: true });
	const order = workspace.getByRole('list', { name: 'Chapter order', exact: true });
	return {
		workspace,
		open: page.getByRole('button', { name: 'Open Git Sample', exact: true }),
		save: page.getByRole('button', { name: 'Save Git Sample', exact: true }),
		copy: page.getByRole('button', { name: 'Copy Saved Revision', exact: true }),
		recover: page.getByRole('button', { name: 'Recover Editable Project', exact: true }),
		draft: authored.getByRole('textbox', { name: 'Edit Chapter Five', exact: true }),
		chapters: order.getByRole('listitem'),
		moveBefore: workspace.getByRole('button', {
			name: 'Move Chapter Six before Chapter Five',
			exact: true,
		}),
		moveAfter: workspace.getByRole('button', {
			name: 'Move Chapter Six after Chapter Five',
			exact: true,
		}),
	};
}

async function prependText(page: Page, draft: Locator, text: string) {
	await draft.locator('h2').click({ position: { x: 1, y: 8 } });
	await page.keyboard.insertText(text);
}

function expectSaveCall(call: InvokeCall, baseCommit: string, order: string[], heading: string) {
	expect(call).toStrictEqual({
		command: saveCommand,
		args: {
			attempt: expect.any(String),
			baseCommit,
			outline: expect.any(String),
			chapterFive: expect.any(String),
			chapterSix: expect.any(String),
		},
	});
	const args = call.args as { outline: string; chapterFive: string; chapterSix: string };
	expect(JSON.parse(args.outline)).toEqual(order);
	expect(JSON.parse(args.chapterFive)).toEqual(chapterFive(heading));
	expect(JSON.parse(args.chapterSix)).toEqual(chapterSix);
}

test('checks a lost Git save reply without acknowledging edits made during Save', async ({
	page,
}) => {
	const firstSave = Promise.withResolvers<void>();
	let saves = 0;
	const calls = await mockNativeTrial(page, async ({ command }) => {
		if (command === openCommand) {
			return { result: savedRevision };
		}
		if (command === saveCommand) {
			saves++;
			if (saves === 1) {
				await firstSave.promise;
				return { error: 'Save reply was lost.' };
			}
			return { result: { commit: secondCommit, visibleFilesCurrent: true, indexCurrent: true } };
		}
		if (command === checkCommand) {
			return { result: { commit: firstCommit, visibleFilesCurrent: true, indexCurrent: true } };
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { open, save, draft, chapters, moveBefore, moveAfter } = gitControls(page);
	const heading = draft.locator('h2');
	const pending = page.getByText(pendingMessage, { exact: true });
	const clean = page.getByText(cleanMessage, { exact: true });
	await page.goto('/');
	await expect(open).toBeEnabled();
	await expect(draft).toHaveCount(0);
	expect(calls).toEqual([]);

	await open.click();
	await expect(draft).toBeEditable();
	await expect(heading).toHaveText(seedHeading);
	await expect(chapters).toHaveText(['Chapter Five', 'Chapter Six']);
	await expect(clean).toBeVisible();
	expect(calls).toEqual([{ command: openCommand, args: {} }]);

	const capturedHeading = `New ${seedHeading}`;
	await prependText(page, draft, 'New ');
	await expect(heading).toHaveText(capturedHeading);
	await expect(pending).toBeVisible();
	await moveBefore.click();
	await expect(chapters).toHaveText(['Chapter Six', 'Chapter Five']);
	await expect(moveAfter).toBeVisible();

	const laterHeading = `Later ${capturedHeading}`;
	try {
		await save.click();
		await expect.poll(() => calls.length).toBe(2);
		expectSaveCall(calls[1], initialCommit, movedOrder, capturedHeading);
		await expect(draft).toBeEditable();
		await prependText(page, draft, 'Later ');
		await expect(heading).toHaveText(laterHeading);
	} finally {
		firstSave.resolve();
	}

	const check = page.getByRole('button', { name: 'Check Save', exact: true });
	await expect(check).toBeEnabled();
	await expect(save).toBeDisabled();
	await check.click();
	await expect(page.getByText(firstCommit, { exact: true })).toBeVisible();
	const { attempt } = calls[1].args as { attempt: string };
	expect(calls[2]).toEqual({ command: checkCommand, args: { attempt, baseCommit: initialCommit } });
	await expect(save).toBeEnabled();
	await expect(pending).toBeVisible();
	await expect(clean).toHaveCount(0);
	await expect(heading).toHaveText(laterHeading);
	await expect(chapters).toHaveText(['Chapter Six', 'Chapter Five']);
	await save.click();
	await expect(clean).toBeVisible();
	await expect(pending).toHaveCount(0);
	expect(calls).toHaveLength(4);
	expectSaveCall(calls[3], firstCommit, movedOrder, laterHeading);
});

for (const { failure, visibleFilesCurrent, warning } of [
	{ failure: 'visible refresh failed', visibleFilesCurrent: false, warning: refreshWarning },
	{ failure: 'index publish failed', visibleFilesCurrent: true, warning: indexWarning },
]) {
	test(`acknowledges and copies the Git commit but blocks further saves when ${failure}`, async ({
		page,
	}) => {
		const calls = await mockNativeTrial(page, ({ command }) => {
			if (command === openCommand) {
				return { result: savedRevision };
			}
			if (command === saveCommand) {
				return { error: 'Save reply was lost.' };
			}
			if (command === checkCommand) {
				return { result: { commit: firstCommit, visibleFilesCurrent, indexCurrent: false } };
			}
			if (command === copyCommand) {
				return { result: true };
			}
			return { error: `Unexpected Tauri command: ${command}` };
		});
		const { open, save, copy, draft, moveBefore, moveAfter, chapters } = gitControls(page);
		await page.goto('/');
		await open.click();
		await expect(draft).toBeEditable();
		await moveBefore.click();
		await save.click();
		const check = page.getByRole('button', { name: 'Check Save', exact: true });
		await expect(check).toBeEnabled();
		await expect(copy).toHaveCount(0);
		await check.click();
		await expect(page.getByRole('alert')).toHaveText(warning);
		await expect(page.getByText(firstCommit, { exact: true })).toBeVisible();
		await expect(page.getByText(cleanMessage, { exact: true })).toBeVisible();
		await expect(save).toBeDisabled();
		expect(calls).toHaveLength(3);
		expect(calls[0]).toEqual({ command: openCommand, args: {} });
		expectSaveCall(calls[1], initialCommit, movedOrder, seedHeading);

		await moveAfter.click();
		await expect(chapters).toHaveText(['Chapter Five', 'Chapter Six']);
		await expect(page.getByText(pendingMessage, { exact: true })).toBeVisible();
		await expect(save).toBeDisabled();

		await copy.click();
		await expect(page.getByText('Saved revision copied.', { exact: true })).toBeVisible();
		await expect(save).toBeDisabled();
		expect(calls.slice(3)).toEqual([{ command: copyCommand, args: {} }]);
	});
}

test('keeps the Git draft pending and lets the user retry after a staged index refusal', async ({
	page,
}) => {
	let saves = 0;
	const calls = await mockNativeTrial(page, ({ command }) => {
		if (command === openCommand) {
			return { result: savedRevision };
		}
		if (command === saveCommand) {
			saves++;
			if (saves === 1) {
				return { error: stagingRefusal };
			}
			return { result: { commit: firstCommit, visibleFilesCurrent: true, indexCurrent: true } };
		}
		if (command === checkCommand) {
			return { result: null };
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { open, save, copy, draft } = gitControls(page);
	const heading = `New ${seedHeading}`;
	const alert = page.getByRole('alert');
	await page.goto('/');
	await open.click();
	await expect(draft).toBeEditable();
	await prependText(page, draft, 'New ');
	await save.click();
	await expect(alert).toHaveText(
		`Could not confirm Save: ${stagingRefusal} Your working draft is still open.`,
	);
	await expect(page.getByText(initialCommit, { exact: true })).toBeVisible();
	await expect(page.getByText(pendingMessage, { exact: true })).toBeVisible();
	await expect(draft.locator('h2')).toHaveText(heading);
	await expect(copy).toHaveCount(0);
	await expect(save).toBeDisabled();
	expectSaveCall(calls[1], initialCommit, originalOrder, heading);
	await page.getByRole('button', { name: 'Check Save', exact: true }).click();
	await expect(save).toBeEnabled();
	expect(calls).toHaveLength(3);

	await save.click();
	await expect(page.getByText(cleanMessage, { exact: true })).toBeVisible();
	await expect(page.getByText(firstCommit, { exact: true })).toBeVisible();
	await expect(alert).toHaveCount(0);
	expect(calls).toHaveLength(4);
	expectSaveCall(calls[3], initialCommit, originalOrder, heading);
});

test('leaves the Git draft pending when Check Save finds an unrelated tip', async ({ page }) => {
	const calls = await mockNativeTrial(page, ({ command }) => {
		if (command === openCommand) {
			return { result: savedRevision };
		}
		if (command === saveCommand) {
			return { error: 'Save reply was lost.' };
		}
		if (command === checkCommand) {
			return { error: 'The saved commit changed.' };
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { open, save, draft, copy } = gitControls(page);
	const check = page.getByRole('button', { name: 'Check Save', exact: true });
	await page.goto('/');
	await open.click();
	await expect(draft).toBeEditable();
	await prependText(page, draft, 'New ');
	await save.click();
	await check.click();
	await expect(page.getByRole('alert')).toContainText('The saved commit changed.');
	await expect(draft.locator('h2')).toHaveText(`New ${seedHeading}`);
	await expect(page.getByText(initialCommit, { exact: true })).toBeVisible();
	await expect(page.getByText(pendingMessage, { exact: true })).toBeVisible();
	await expect(save).toBeDisabled();
	await expect(copy).toHaveCount(0);
	expect(calls.map(({ command }) => command)).toEqual([openCommand, saveCommand, checkCommand]);
});

test('offers only the plain-file copy for ordinary read-only Git inspection', async ({ page }) => {
	await mockNativeTrial(
		page,
		({ command }) => {
			if (command === openCommand) {
				return { result: savedRevision };
			}
			return { error: `Unexpected Tauri command: ${command}` };
		},
		'inspect',
	);
	const { open, copy, recover } = gitControls(page);
	await page.goto('/');
	await open.click();
	await expect(copy).toBeVisible();
	await expect(recover).toHaveCount(0);
	await expect(page.getByRole('button', { name: freshCopyLabel, exact: true })).toHaveCount(0);
});

const changedPath = 'chapters/chapter-five.json';
const recoveryCases = [
	{
		scenario: 'visible files match but the Git index is locked',
		differences: [],
		recovery: { locks: ['index'] },
		lockLabels: ['Staging index lock'],
	},
	{
		scenario: 'visible files differ and both Git locks are present',
		differences: [{ path: changedPath, kind: 'changed' }],
		recovery: { locks: ['branch', 'index'] },
		lockLabels: ['Branch lock', 'Staging index lock'],
	},
	{
		scenario: 'visible files differ without Git locks',
		differences: [{ path: changedPath, kind: 'changed' }],
		recovery: { locks: [] },
		lockLabels: [],
	},
] satisfies Array<
	Required<Pick<OpenReport, 'differences' | 'recovery'>> & {
		scenario: string;
		lockLabels: string[];
	}
>;

for (const { scenario, differences, recovery, lockLabels } of recoveryCases) {
	test(`copies and recovers a read-only Git revision when ${scenario}`, async ({ page }) => {
		const calls = await mockNativeTrial(page, ({ command }) => {
			if (command === openCommand) {
				return { result: { ...savedRevision, differences, recovery } };
			}
			if (command === copyCommand || command === recoverCommand) {
				return { result: true };
			}
			return { error: `Unexpected Tauri command: ${command}` };
		});
		const { workspace, open, save, copy, recover, draft, chapters, moveBefore, moveAfter } =
			gitControls(page);
		const inspection = workspace.getByRole('region', { name: 'Saved Git revision', exact: true });
		const locks = inspection.getByRole('region', { name: 'Git locks at open', exact: true });
		const visibleDifferences = inspection.getByRole('region', { name: 'Visible File Differences' });
		const matches = inspection.getByText('Visible files match the saved revision.', {
			exact: true,
		});
		const chapter = workspace.getByLabel('Saved Chapter Five', { exact: true });
		const preview = workspace.getByRole('region', { name: 'Page preview' }).locator('.ProseMirror');

		await page.goto('/');
		await open.click();
		await expect(
			inspection.getByText(`The saved commit ${initialCommit} is readable.`),
		).toBeVisible();
		await expect(chapters).toHaveText(['Chapter Five', 'Chapter Six']);
		await expect(chapter).toHaveAttribute('contenteditable', 'false');
		await expect(chapter.getByRole('heading', { name: seedHeading })).toBeVisible();
		await expect(preview).toHaveAttribute('contenteditable', 'false');
		await expect(preview.getByRole('heading', { name: seedHeading })).toBeVisible();
		await expect(draft).toHaveCount(0);
		await expect(moveBefore).toHaveCount(0);
		await expect(moveAfter).toHaveCount(0);
		await expect(save).toHaveCount(0);

		if (differences.length > 0) {
			await expect(visibleDifferences).toContainText(`${changedPath} — Different contents`);
			await expect(matches).toHaveCount(0);
		} else {
			await expect(matches).toBeVisible();
			await expect(visibleDifferences).toHaveCount(0);
		}
		if (lockLabels.length > 0) {
			await expect(locks.getByRole('listitem')).toHaveText(lockLabels);
		} else {
			await expect(
				locks.getByText('No Git locks were found when this sample was opened.'),
			).toBeVisible();
		}
		await expect(
			inspection.getByText(
				'The copy contains only files from the saved revision. It does not include Git history or unsaved edits.',
			),
		).toBeVisible();
		await copy.click();
		await expect(inspection.getByText('Saved revision copied.', { exact: true })).toBeVisible();
		await recover.click();
		await expect(inspection.getByText(recoverySuccess, { exact: true })).toBeVisible();
		await expect(
			inspection.getByText('Restart the trial and select WIDE Recovered Project.', { exact: true }),
		).toBeVisible();
		await expect(chapter).toHaveAttribute('contenteditable', 'false');
		expect(calls).toEqual([
			{ command: openCommand, args: {} },
			{ command: copyCommand, args: {} },
			{ command: recoverCommand, args: {} },
		]);
	});
}

test('requires confirmation before choosing a folder for an editable copy without history', async ({
	page,
}) => {
	let attempts = 0;
	const calls = await mockNativeTrial(page, ({ command }) => {
		if (command === openCommand) {
			return { result: { ...savedRevision, recovery: { locks: ['index'] } } };
		}
		if (command === freshCopyCommand) {
			attempts += 1;
			return { result: attempts > 1 };
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { open, workspace, save } = gitControls(page);
	const freshCopy = workspace.getByRole('button', { name: freshCopyLabel, exact: true });
	const confirmation = workspace.getByRole('dialog', { name: freshCopyLabel, exact: true });
	const choose = confirmation.getByRole('button', { name: 'Choose Destination', exact: true });
	const recovery = workspace.getByRole('region', { name: 'Editable project recovery' });
	const status = recovery.getByRole('status');

	await page.goto('/');
	await open.click();
	await freshCopy.click();
	await expect(confirmation).toHaveAccessibleDescription(
		/Earlier revisions stay in the original project/,
	);
	await confirmation.getByRole('button', { name: 'Cancel', exact: true }).click();
	await expect(confirmation).not.toBeVisible();
	expect(calls).toEqual([{ command: openCommand, args: {} }]);

	await freshCopy.click();
	await choose.click();
	await expect(freshCopy).toBeEnabled();
	await expect(status).toHaveCount(0);
	expect(attempts).toBe(1);

	await freshCopy.click();
	await choose.click();
	await expect(status).toContainText('Editable copy without history created.');
	await expect(status).toContainText('WIDE Fresh History Project');
	await expect(save).toHaveCount(0);
	expect(calls.slice(1)).toEqual([
		{ command: freshCopyCommand, args: {} },
		{ command: freshCopyCommand, args: {} },
	]);
});

test('clears an editable recovery failure when the user retries and cancels', async ({ page }) => {
	const retry = Promise.withResolvers<InvokeReply>();
	let attempts = 0;
	const calls = await mockNativeTrial(page, ({ command }) => {
		if (command === openCommand) {
			return { result: { ...savedRevision, recovery: { locks: ['index'] } } };
		}
		if (command === recoverCommand) {
			attempts++;
			if (attempts === 1) {
				return { error: 'The destination is not writable.' };
			}
			return retry.promise;
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { open, recover } = gitControls(page);
	const recovery = page.getByRole('region', { name: 'Editable project recovery' });
	const alert = recovery.getByRole('alert');
	await page.goto('/');
	await open.click();
	await recover.click();
	await expect(alert).toHaveText(
		'Could not recover an editable project: The destination is not writable.',
	);
	try {
		await recover.click();
		await expect(recover).toBeDisabled();
		await expect(alert).toHaveCount(0);
		await expect(recovery.getByRole('status')).toHaveText('Preparing editable recovery…');
	} finally {
		retry.resolve({ result: false });
	}
	await expect(recover).toBeEnabled();
	await expect(recovery.getByRole('status')).toHaveCount(0);
	await expect(alert).toHaveCount(0);
	expect(calls.slice(1)).toEqual([
		{ command: recoverCommand, args: {} },
		{ command: recoverCommand, args: {} },
	]);
});

test('reports native refusal to open dirty visible files without mounting a writable Git sample', async ({
	page,
}) => {
	const calls = await mockNativeTrial(page, ({ command }) => {
		if (command === openCommand) {
			return { error: dirtyRefusal };
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { workspace, open, draft, save } = gitControls(page);
	await page.goto('/');
	await open.click();
	await expect(page.getByRole('alert')).toHaveText(dirtyRefusal);
	await expect(
		page.getByText(
			'Use the read-only Git inspection mode to inspect a generated sample without editing it.',
		),
	).toBeVisible();
	await expect(workspace).toHaveCount(0);
	await expect(draft).toHaveCount(0);
	await expect(save).toHaveCount(0);
	expect(calls).toEqual([{ command: openCommand, args: {} }]);
});
