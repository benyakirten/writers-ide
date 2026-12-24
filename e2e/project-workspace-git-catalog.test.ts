import { expect, test, type Page } from '@playwright/test';
import type { GitCatalogVerification } from '../src/lib/editor/project-workspace-trial/git-catalog';
import type { GitSaveReceipt } from '../src/lib/editor/project-workspace-trial/git-inspection';

const openCommand = 'project_save_trial_git_catalog_open';
const chapterCommand = 'project_save_trial_git_catalog_chapter';
const verifyCommand = 'project_save_trial_git_catalog_verify';
const enableCommand = 'project_save_trial_git_catalog_enable_editing';
const saveCommand = 'project_save_trial_git_save';
const catalog = {
	commit: '0123456789abcdef0123456789abcdef01234567',
	outline: JSON.stringify(['chapter-six', 'chapter-five']),
	readMs: 2.5,
};

type Call = { command: string; args: unknown };
type EditableReport = {
	commit: string;
	outline: string;
	chapterFive: string;
	chapterSix: string;
	differences: [];
};
type Reply =
	| {
			result:
				| typeof catalog
				| { document: string; readMs: number }
				| GitCatalogVerification
				| EditableReport
				| GitSaveReceipt
				| null;
	  }
	| { error: string };
interface MockInvoke {
	(call: Call): Reply | Promise<Reply>;
}

function chapterDocument(heading: string): string {
	return JSON.stringify({
		type: 'doc',
		content: [{ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: heading }] }],
	});
}

function chapter(heading: string): Reply {
	return { result: { document: chapterDocument(heading), readMs: 3 } };
}

function verification(outcome: GitCatalogVerification['outcome']): Reply {
	return { result: { commit: catalog.commit, elapsedMs: 12.5, outcome } };
}

async function mockCatalog(page: Page, handle: MockInvoke, editable = false): Promise<Call[]> {
	const calls: Call[] = [];
	await page.exposeFunction('invokeGitCatalogTrial', (call: Call) => {
		calls.push(call);
		return handle(call);
	});
	await page.addInitScript((editable) => {
		async function invoke(command: string, args: unknown) {
			const handle = Reflect.get(window, 'invokeGitCatalogTrial') as MockInvoke;
			const reply = await handle({ command, args });
			if ('error' in reply) {
				throw reply.error;
			}
			return reply.result;
		}
		Object.defineProperties(window, {
			__writersIdeProjectSaveTrial: { value: true },
			__writersIdeGitCatalogTrial: { value: true },
			__writersIdeGitCatalogEditTrial: { value: editable },
			__TAURI_INTERNALS__: { value: { invoke } },
		});
	}, editable);
	return calls;
}

function controls(page: Page) {
	const view = page.getByRole('region', { name: 'Read-only Git catalog', exact: true });
	return {
		view,
		checked: view.getByRole('region', { name: 'Project verification' }),
		open: page.getByRole('button', { name: 'Open Git Catalog', exact: true }),
		order: view.getByRole('list', { name: 'Chapter order' }),
		five: view.getByRole('button', { name: 'Chapter Five', exact: true }),
		six: view.getByRole('button', { name: 'Chapter Six', exact: true }),
		authored: view.getByRole('region', { name: 'Authored chapter' }),
	};
}

test('opens the outline before reading a body and shows only the requested saved chapter', async ({
	page,
}) => {
	const held = Promise.withResolvers<Reply>();
	const background = Promise.withResolvers<Reply>();
	const calls = await mockCatalog(page, ({ command, args }) => {
		if (command === openCommand) {
			return { result: catalog };
		}
		if (command === verifyCommand) {
			return background.promise;
		}
		if (command === chapterCommand) {
			const selection = args as { chapter: string };
			return selection.chapter === 'chapter-six' ? held.promise : chapter('Harbor approach');
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { open, view, checked, order, authored, five, six } = controls(page);
	await page.goto('/');
	await open.click();
	await expect(order.getByRole('listitem')).toHaveText(['Chapter Six', 'Chapter Five']);
	await expect(view).toContainText(catalog.commit);
	await expect(checked).toHaveText('Checking the visible files and staging index…');
	await expect(authored).toHaveCount(0);
	await expect(page.getByRole('button', { name: /save|copy|recover|move chapter/i })).toHaveCount(
		0,
	);
	await expect
		.poll(() => calls)
		.toEqual([
			{ command: openCommand, args: {} },
			{ command: verifyCommand, args: {} },
		]);

	await six.click();
	try {
		await expect(view.getByRole('status')).toHaveText('Loading Chapter Six…');
		await expect(five).toBeDisabled();
		await expect(authored).toHaveCount(0);
	} finally {
		held.resolve(chapter('At the quay'));
	}
	await expect(authored.getByLabel('Saved Chapter Six')).toHaveAttribute(
		'contenteditable',
		'false',
	);
	await expect(authored.getByRole('heading', { name: 'At the quay' })).toBeVisible();
	await five.click();
	await expect(authored.getByRole('heading', { name: 'Harbor approach' })).toBeVisible();
	await expect(authored.getByLabel('Saved Chapter Six')).toHaveCount(0);
	expect(calls.slice(2)).toEqual([
		{ command: chapterCommand, args: { chapter: 'chapter-six' } },
		{ command: chapterCommand, args: { chapter: 'chapter-five' } },
	]);
	background.resolve(verification({ status: 'verified' }));
	await expect(checked).toContainText('Verified: the visible files and staging index matched');
	await expect(authored.getByLabel('Saved Chapter Five')).toHaveAttribute(
		'contenteditable',
		'false',
	);
	await expect(view.getByRole('button', { name: /enable editing|save/i })).toHaveCount(0);
});

test('allows retry after picker cancellation and keeps the outline after a chapter read fails', async ({
	page,
}) => {
	let opens = 0;
	let reads = 0;
	await mockCatalog(page, ({ command }) => {
		if (command === openCommand) {
			opens += 1;
			return { result: opens === 1 ? null : catalog };
		}
		if (command === verifyCommand) {
			return verification({
				status: 'differences-found',
				files: [{ path: 'chapters/chapter-five.json', kind: 'changed' }],
				indexMatches: false,
			});
		}
		if (command === chapterCommand) {
			reads += 1;
			return reads === 1 ? { error: 'Saved object unavailable.' } : chapter('At the quay');
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { open, view, checked, six, authored, order } = controls(page);
	await page.goto('/');
	await open.click();
	await expect(open).toBeEnabled();
	await expect(view).toHaveCount(0);
	await open.click();
	await six.click();
	await expect(view.getByRole('alert')).toHaveText(
		'Could not load Chapter Six: Saved object unavailable.',
	);
	await expect(order.getByRole('listitem')).toHaveCount(2);
	await expect(checked).toContainText('Differences found.');
	await expect(checked).toContainText('chapters/chapter-five.json — Different contents');
	await expect(checked).toContainText('The staging index does not match');
	await expect(authored).toHaveCount(0);
	await six.click();
	await expect(authored.getByRole('heading', { name: 'At the quay' })).toBeVisible();
	await expect(view.getByRole('alert')).toHaveCount(0);
});

test('shows a branch change as interrupted and keeps the pinned chapter available', async ({
	page,
}) => {
	await mockCatalog(page, ({ command }) => {
		if (command === openCommand) {
			return { result: catalog };
		}
		if (command === verifyCommand) {
			return verification({ status: 'check-interrupted', reason: 'Saved main changed.' });
		}
		if (command === chapterCommand) {
			return chapter('Harbor approach');
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { open, view, five, checked, authored } = controls(page);
	await page.goto('/');
	await open.click();
	await expect(checked).toContainText('Check interrupted: Saved main changed.');
	await expect(view).toContainText(catalog.commit);
	await five.click();
	await expect(authored.getByRole('heading', { name: 'Harbor approach' })).toBeVisible();
});

test('requires an explicit successful handoff before exposing the existing editor and Save', async ({
	page,
}) => {
	const admission = Promise.withResolvers<Reply>();
	const saved = '123456789abcdef0123456789abcdef012345678';
	const calls = await mockCatalog(
		page,
		({ command }) => {
			if (command === openCommand) {
				return { result: catalog };
			}
			if (command === verifyCommand) {
				return verification({ status: 'verified' });
			}
			if (command === enableCommand) {
				return admission.promise;
			}
			if (command === saveCommand) {
				return { result: { commit: saved, visibleFilesCurrent: true, indexCurrent: true } };
			}
			return { error: `Unexpected Tauri command: ${command}` };
		},
		true,
	);
	const { open, view } = controls(page);
	const enable = view.getByRole('button', { name: 'Enable Editing', exact: true });
	const editor = page.getByRole('textbox', { name: 'Edit Chapter Five' });
	const save = page.getByRole('button', { name: 'Save Git Sample', exact: true });
	await page.goto('/');
	await open.click();
	await expect(enable).toBeEnabled();
	await expect(editor).toHaveCount(0);
	await expect(save).toHaveCount(0);
	expect(calls.map(({ command }) => command)).toEqual([openCommand, verifyCommand]);
	await enable.click();
	try {
		await expect(view.getByRole('status')).toHaveText(
			'Rechecking the saved revision before editing…',
		);
		await expect(editor).toHaveCount(0);
	} finally {
		admission.resolve({
			result: {
				commit: catalog.commit,
				outline: catalog.outline,
				chapterFive: chapterDocument('Harbor approach'),
				chapterSix: chapterDocument('At the quay'),
				differences: [],
			},
		});
	}
	await expect(editor).toBeEditable();
	await expect(view).toHaveCount(0);
	await expect(save).toBeDisabled();
	await page.getByRole('button', { name: 'Move Chapter Six after Chapter Five' }).click();
	await save.click();
	await expect(page.getByText(saved, { exact: true })).toBeVisible();
	expect(calls.at(-1)).toMatchObject({
		command: saveCommand,
		args: { baseCommit: catalog.commit },
	});
});

test('a refused handoff leaves the selected chapter and outline read-only', async ({ page }) => {
	await mockCatalog(
		page,
		({ command }) => {
			if (command === openCommand) {
				return { result: catalog };
			}
			if (command === verifyCommand) {
				return verification({ status: 'verified' });
			}
			if (command === chapterCommand) {
				return chapter('Harbor approach');
			}
			if (command === enableCommand) {
				return { error: 'The Git sample’s saved commit changed.' };
			}
			return { error: `Unexpected Tauri command: ${command}` };
		},
		true,
	);
	const { open, view, five, authored, order } = controls(page);
	await page.goto('/');
	await open.click();
	await five.click();
	await expect(authored.getByRole('heading', { name: 'Harbor approach' })).toBeVisible();
	await view.getByRole('button', { name: 'Enable Editing', exact: true }).click();
	await expect(view.getByRole('alert')).toHaveText(
		'Could not enable editing: The Git sample’s saved commit changed.',
	);
	await expect(order.getByRole('listitem')).toHaveText(['Chapter Six', 'Chapter Five']);
	await expect(authored.getByLabel('Saved Chapter Five')).toHaveAttribute(
		'contenteditable',
		'false',
	);
	await expect(page.getByRole('button', { name: 'Save Git Sample', exact: true })).toHaveCount(0);
});
