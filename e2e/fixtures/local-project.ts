import type { Locator, Page } from '@playwright/test';

export type Call = { command: string; args?: Record<string, unknown> };

interface Handle {
	(call: Call): unknown;
}

type DesktopOptions = {
	desktopDefaults?: boolean;
	chapterEditor?: boolean;
	gitUndoTrial?: boolean;
	manuscriptMergeTrial?: boolean;
	manuscriptPaginationTrial?: boolean;
	pagedChapterTrial?: boolean;
	pagedNeighborTrial?: boolean;
	nativeFileMenu?: boolean;
};

export async function mockDesktop(
	page: Page,
	handle: Handle,
	options: DesktopOptions = {},
): Promise<Call[]> {
	const calls: Call[] = [];
	await page.exposeFunction('invokeLocalProject', async (call: Call) => {
		calls.push(call);
		try {
			return { value: await handle(call) };
		} catch (error) {
			return { error: String(error) };
		}
	});
	await page.addInitScript(
		({
			desktopDefaults,
			chapterEditor,
			gitUndoTrial,
			boundedPageTrial,
			manuscriptMergeTrial,
			manuscriptPaginationTrial,
			pagedChapterTrial,
			pagedNeighborTrial,
			nativeFileMenu,
		}) => {
			const callbacks = new Map<number, (event: unknown) => void>();
			const listeners = new Map<string, number>();
			function transformCallback(callback: (event: unknown) => void): number {
				const id = callbacks.size + 1;
				callbacks.set(id, callback);
				return id;
			}
			async function invoke(command: string, args?: Record<string, unknown>) {
				if (command === 'plugin:event|listen' && typeof args?.event === 'string') {
					const listener = args.handler as number;
					listeners.set(args.event, listener);
					return listener;
				}
				if (command === 'plugin:event|unlisten') {
					return;
				}
				const bridge = Reflect.get(window, 'invokeLocalProject') as Handle;
				const reply = (await bridge({ command, args })) as { value: unknown } | { error: string };
				if ('error' in reply) {
					throw reply.error;
				}
				return reply.value;
			}
			function emit(event: string, payload?: unknown): void {
				const listener = listeners.get(event);
				if (listener === undefined) {
					throw new Error(`No listener for ${event}`);
				}
				callbacks.get(listener)?.({ event, id: listener, payload });
			}
			Object.defineProperties(window, {
				...(desktopDefaults
					? { isTauri: { value: true } }
					: { __writersIdeLocalProjects: { value: true } }),
				...(chapterEditor && { __writersIdeProjectChapterEditor: { value: true } }),
				...(gitUndoTrial && { __writersIdeGitUndoTrial: { value: true } }),
				...(boundedPageTrial && { __writersIdeBoundedPageTrial: { value: true } }),
				...(manuscriptMergeTrial && { __writersIdeManuscriptMergeTrial: { value: true } }),
				...(manuscriptPaginationTrial && {
					__writersIdeManuscriptPaginationTrial: { value: true },
				}),
				...(pagedChapterTrial && { __writersIdePagedChapterTrial: { value: true } }),
				...(pagedNeighborTrial && { __writersIdePagedNeighborTrial: { value: true } }),
				...(nativeFileMenu && { __writersIdeNativeProjectFileMenu: { value: true } }),
				__TAURI_INTERNALS__: { value: { invoke, transformCallback } },
				__TAURI_EVENT_PLUGIN_INTERNALS__: { value: { unregisterListener() {} } },
				emitLocalProjectExit: { value: () => emit('local-project-exit-requested') },
				emitNativeSettings: { value: () => emit('workspace-settings-requested') },
				emitNativeFileAction: {
					value: (action: unknown) => emit('local-project-file-action', action),
				},
			});
		},
		{ ...options, boundedPageTrial: process.env.WIDE_PROJECT_BOUNDED_PAGE_TRIAL === '1' },
	);
	return calls;
}

export type FileAction =
	| 'New Project…'
	| 'Open Project…'
	| 'Save Project'
	| 'Update Project Files'
	| 'Close Project';

export async function openFile(page: Page, action: FileAction): Promise<Locator> {
	await page.getByRole('button', { name: 'File', exact: true }).click();
	const menu = page.getByRole('menu', { name: 'File' });
	return menu.getByRole('menuitem', { name: action, exact: true });
}

export async function chooseFile(page: Page, action: FileAction): Promise<void> {
	const item = await openFile(page, action);
	await item.click();
}
