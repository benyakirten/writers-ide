import { expect, test, type Page } from '@playwright/test';

const openCommand = 'project_save_trial_git_catalog_open';
const chapterCommand = 'project_save_trial_git_catalog_chapter';
const catalog = {
	commit: '0123456789abcdef0123456789abcdef01234567',
	outline: JSON.stringify(['chapter-six', 'chapter-five']),
	readMs: 2.5,
};

type Call = { command: string; args: unknown };
type Reply =
	| { result: typeof catalog | { document: string; readMs: number } | null }
	| { error: string };
interface MockInvoke {
	(call: Call): Reply | Promise<Reply>;
}

function chapter(heading: string): Reply {
	const document = JSON.stringify({
		type: 'doc',
		content: [{ type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: heading }] }],
	});
	return { result: { document, readMs: 3 } };
}

async function mockCatalog(page: Page, handle: MockInvoke): Promise<Call[]> {
	const calls: Call[] = [];
	await page.exposeFunction('invokeGitCatalogTrial', (call: Call) => {
		calls.push(call);
		return handle(call);
	});
	await page.addInitScript(() => {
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
			__TAURI_INTERNALS__: { value: { invoke } },
		});
	});
	return calls;
}

function controls(page: Page) {
	const view = page.getByRole('region', { name: 'Read-only Git catalog', exact: true });
	return {
		view,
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
	const calls = await mockCatalog(page, ({ command, args }) => {
		if (command === openCommand) {
			return { result: catalog };
		}
		if (command === chapterCommand) {
			const selection = args as { chapter: string };
			return selection.chapter === 'chapter-six' ? held.promise : chapter('Harbor approach');
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { open, view, order, authored, five, six } = controls(page);
	await page.goto('/');
	await open.click();
	await expect(order.getByRole('listitem')).toHaveText(['Chapter Six', 'Chapter Five']);
	await expect(view).toContainText(catalog.commit);
	await expect(view).toContainText('Visible files have not been checked.');
	await expect(authored).toHaveCount(0);
	await expect(page.getByRole('button', { name: /save|copy|recover|move chapter/i })).toHaveCount(
		0,
	);
	expect(calls).toEqual([{ command: openCommand, args: {} }]);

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
	expect(calls.slice(1)).toEqual([
		{ command: chapterCommand, args: { chapter: 'chapter-six' } },
		{ command: chapterCommand, args: { chapter: 'chapter-five' } },
	]);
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
		if (command === chapterCommand) {
			reads += 1;
			return reads === 1 ? { error: 'Saved object unavailable.' } : chapter('At the quay');
		}
		return { error: `Unexpected Tauri command: ${command}` };
	});
	const { open, view, six, authored, order } = controls(page);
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
	await expect(authored).toHaveCount(0);
	await six.click();
	await expect(authored.getByRole('heading', { name: 'At the quay' })).toBeVisible();
	await expect(view.getByRole('alert')).toHaveCount(0);
});
