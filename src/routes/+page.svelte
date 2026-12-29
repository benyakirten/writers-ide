<script lang="ts">
	import { isTauri } from '@tauri-apps/api/core';
	import { onMount, tick } from 'svelte';
	import { TooltipProvider } from '@writers-ide/components';
	import TooltipManager from '$lib/services/tooltip.svelte';
	import BundledPluginManager from '$lib/plugins/BundledPluginManager.svelte';
	import {
		acquireBundledApplicationSession,
		type BundledSessionLease,
	} from '$lib/plugins/bundled-application-session';
	import Editor from '$lib/editor/Editor.svelte';
	import {
		BUNDLED_BASIC_MENU_PLACEMENT_ID,
		BUNDLED_PROJECT_OUTLINE_PLACEMENT_ID,
	} from '$lib/plugins/bundled-identities';
	import HorizontalBars, {
		HorizontalBarPosition,
	} from '$lib/editor/state/horizontal-bar-state.svelte';
	import VerticalBars, { VerticalBarPosition } from '$lib/editor/state/vertical-bar-state.svelte';
	import TransferHandler from '$lib/editor/state/bar-transfer-handler.svelte';
	import { isDesktopSaveTrial } from '$lib/editor/project-workspace-trial/desktop-mode';

	import Shortcuts from '$lib/services/shortcuts.svelte';
	import TabRegistry from '$lib/editor/state/tab-state-registry.svelte';
	import ProseMirrorView from '$lib/editor/prosemirror/view/ProseMirrorView.svelte';
	import tabState from '$lib/editor/state/tab-state.svelte';
	import { builtInShortcuts } from './shortcuts';

	import type { CloseVerificationPhase } from '$lib/plugins/session-close-verification';

	const managedStartup = import.meta.env.MODE === 'session-close-safety';
	let closePhase = $state<CloseVerificationPhase>('idle');
	let cancelClose = $state<(() => void) | undefined>();
	let confirmDiscard = $state<(() => void) | undefined>();

	let lease = $state.raw<BundledSessionLease | null>(null);
	let startupError = $state('');
	let showProjectTrial = $state(false);
	let localProjectsAvailable = $state(false);
	let manuscriptMergeTrial = $state(false);
	let projectChapterEditor = $state(false);
	let manuscriptPaginationTrial = $state(false);
	let pagedChapterTrial = $state(false);
	let pagedNeighborTrial = $state(false);
	let gitUndoTrial = $state(false);
	let boundedPageTrial = $state(false);

	function reportFailure(error: unknown): void {
		startupError = error instanceof Error ? error.message : String(error);
		console.error('Plugin session unavailable', error);
	}

	onMount(() => {
		let mounted = true;
		let owned: BundledSessionLease | null = null;
		const startup = new AbortController();
		let discardFence:
			| import('$lib/editor/state/workspace-discard-fence.svelte').WorkspaceDiscardFence
			| undefined;
		async function acquire() {
			const { requireManagedWorkspace } = await import('$lib/plugins/session-startup-client');
			document.documentElement.setAttribute('data-managed-startup-client', '');
			const owner = await requireManagedWorkspace(window, startup.signal);
			const verifyAccepted = Reflect.get(window, '__writersIdeVerifyAcceptedClose') === true;
			const verifyDiscard =
				verifyAccepted || Reflect.get(window, '__writersIdeVerifyDiscard') === true;
			const verify = verifyDiscard || Reflect.get(window, '__writersIdeVerifyCloseCancel') === true;
			if (verifyDiscard) {
				const workspace = await import('$lib/editor/state/workspace-discard-fence.svelte');
				discardFence = workspace.workspaceDiscardFence;
			}
			const verification = verify ? await import('$lib/plugins/session-close-verification') : null;
			const ipc = verify ? await import('@tauri-apps/api/core') : null;
			startup.signal.throwIfAborted();
			const acquired = await acquireBundledApplicationSession();
			if (verification && ipc && !startup.signal.aborted) {
				const controls = verification.startCloseVerification({
					owner,
					invoke: (raw) => ipc.invoke('session_close_workspace', { raw }),
					prepare: () => acquired.session.prepareClose(),
					discardFence,
					releaseAccepted: verifyAccepted ? () => acquired.release() : undefined,
					diagnose: verifyAccepted
						? (stage) => document.documentElement.setAttribute(`data-close-diagnostic-${stage}`, '')
						: undefined,
					publish: (phase) => {
						closePhase = phase;
					},
					signal: startup.signal,
					wait: () => new Promise((resolve) => window.setTimeout(resolve, 100)),
				});
				cancelClose = controls.cancel;
				confirmDiscard = verifyDiscard ? controls.confirmDiscard : undefined;
			}
			return acquired;
		}
		const nativeManaged = Reflect.get(window, '__writersIdeManagedStartup') === true;
		if (managedStartup || nativeManaged) {
			document.documentElement.setAttribute('data-managed-startup-route', '');
			console.info(
				managedStartup === nativeManaged
					? 'session-startup-diagnostic:v1:frontend:entry:managed'
					: 'session-startup-diagnostic:v1:frontend:entry:mode-mismatch',
			);
		}
		const localProjectMode =
			!managedStartup &&
			!nativeManaged &&
			!isDesktopSaveTrial() &&
			(isTauri() || Reflect.get(window, '__writersIdeLocalProjects') === true);
		const developmentProject = import.meta.env.DEV && localProjectMode;
		const gitUndoEnabled =
			developmentProject && Reflect.get(window, '__writersIdeGitUndoTrial') === true;
		const pending =
			managedStartup !== nativeManaged
				? Promise.reject(new Error('Workspace startup build mode does not match native mode'))
				: managedStartup
					? acquire()
					: acquireBundledApplicationSession({ trialProjectFileUpdates: gitUndoEnabled });
		void pending
			.then((acquired) => {
				owned = acquired;
				if (!mounted) {
					void acquired.release().catch(reportFailure);
					return;
				}
				Shortcuts.add(builtInShortcuts);

				showProjectTrial =
					!managedStartup &&
					!nativeManaged &&
					(isDesktopSaveTrial() ||
						new URLSearchParams(window.location.search).get('project-workspace-trial') === '1');
				localProjectsAvailable = localProjectMode;
				if (localProjectsAvailable) {
					const left = VerticalBarPosition.InlineStart;
					const outline = VerticalBars.add({ width: 260 }, left);
					TransferHandler.append(left, outline.id, BUNDLED_PROJECT_OUTLINE_PLACEMENT_ID);
				} else {
					TabRegistry.register({ component: ProseMirrorView }, 'prosemirror');
					if (!tabState.active) {
						tabState.create('prosemirror');
					}
				}
				manuscriptMergeTrial =
					localProjectsAvailable &&
					Reflect.get(window, '__writersIdeManuscriptMergeTrial') === true;
				projectChapterEditor =
					localProjectsAvailable &&
					Reflect.get(window, '__writersIdeProjectChapterEditor') === true;
				manuscriptPaginationTrial =
					import.meta.env.DEV &&
					localProjectsAvailable &&
					Reflect.get(window, '__writersIdeManuscriptPaginationTrial') === true;
				gitUndoTrial = gitUndoEnabled;
				boundedPageTrial =
					gitUndoTrial && Reflect.get(window, '__writersIdeBoundedPageTrial') === true;
				pagedNeighborTrial =
					gitUndoTrial ||
					(developmentProject && Reflect.get(window, '__writersIdePagedNeighborTrial') === true);
				pagedChapterTrial =
					pagedNeighborTrial ||
					(developmentProject && Reflect.get(window, '__writersIdePagedChapterTrial') === true);
				if (pagedChapterTrial) {
					const top = HorizontalBarPosition.WindowBlockStart;
					const formatting = HorizontalBars.add({}, top);
					TransferHandler.append(top, formatting.id, BUNDLED_BASIC_MENU_PLACEMENT_ID);
				}
				lease = acquired;
			})
			.catch((error: unknown) => {
				if (mounted) {
					if (managedStartup || nativeManaged) {
						startupError = 'Managed workspace startup refused';
						console.info('session-startup-diagnostic:v1:frontend:entry:failed');
					} else {
						reportFailure(error);
					}
				}
			});
		return () => {
			mounted = false;
			startup.abort();
			if (owned && !discardFence?.confirmed) {
				void owned.release().catch(reportFailure);
			}
		};
	});

	let managerDialog: HTMLDialogElement;
	let managerOpen = $state(false);
	let autoConfirmRoutineChanges = $state(false);
	let managerLauncher: HTMLButtonElement;

	async function openPluginManager(launcher: HTMLButtonElement) {
		managerLauncher = launcher;
		managerOpen = true;
		await tick();
		managerDialog.showModal();
	}
</script>

{#if startupError}
	<p role="alert">
		Plugin session unavailable: {startupError}.
		{managedStartup ? 'No workspace session was started.' : 'Reload the application to retry.'}
	</p>
{:else if lease}
	<TooltipProvider manager={TooltipManager} renderPointer={false}>
		{#if cancelClose}
			<aside aria-label="Close verification" data-close-verification={closePhase}>
				{#if closePhase !== 'idle'}
					<p aria-live="polite">
						{closePhase === 'preparing'
							? 'Preparing to close…'
							: closePhase === 'ready'
								? confirmDiscard
									? 'Discard the whole workspace? Writing is not saved, and this cannot be undone.'
									: 'Close requested (verification only).'
								: closePhase === 'cancelling'
									? 'Cancelling close…'
									: closePhase === 'confirming-discard'
										? 'Verifying the discard cutoff…'
										: closePhase === 'fenced-awaiting'
											? 'Discard cutoff verified. The workspace remains open and frozen.'
											: closePhase === 'host-complete'
												? 'Host cleanup verified. Native drain has not run.'
												: 'Close verification unavailable.'}
					</p>
					{#if closePhase === 'preparing' || closePhase === 'ready'}
						<button type="button" onclick={cancelClose}>Cancel close</button>
					{/if}
					{#if confirmDiscard && closePhase === 'ready'}
						<button type="button" data-confirm-discard onclick={confirmDiscard}
							>Confirm Discard</button
						>
					{/if}
				{/if}
			</aside>
		{/if}
		<Editor
			onplugins={openPluginManager}
			projectWorkspace={localProjectsAvailable ? localProjects : undefined}
		>
			{#snippet workspaceControls()}
				{#if showProjectTrial}
					{#await import('$lib/editor/project-workspace-trial/ProjectWorkspaceTrial.svelte') then { default: ProjectWorkspaceTrial }}
						<ProjectWorkspaceTrial />
					{:catch}
						<p role="alert">Could not load the sample project preview.</p>
					{/await}
				{/if}
			{/snippet}
		</Editor>
	</TooltipProvider>
{:else}
	<p>Starting workspace…</p>
{/if}

{#snippet localProjects()}
	{#await import('$lib/editor/local-project/LocalProjectWorkspace.svelte') then { default: LocalProjectWorkspace }}
		{#if lease}
			<LocalProjectWorkspace
				outlineSlot={lease.session.outlineSlot}
				elementsSlot={lease.session.elementsSlot}
				fileUpdateSlot={lease.session.fileUpdateSlot}
				{manuscriptMergeTrial}
				{projectChapterEditor}
				{manuscriptPaginationTrial}
				{pagedChapterTrial}
				{pagedNeighborTrial}
				{gitUndoTrial}
				{boundedPageTrial}
			/>
		{/if}
	{:catch}
		<p role="alert">Could not load the project workspace.</p>
	{/await}
{/snippet}

<dialog
	bind:this={managerDialog}
	aria-label="Plugin manager"
	onclose={() => {
		managerOpen = false;
		managerLauncher?.focus();
	}}
>
	{#if managerOpen && lease}
		<form method="dialog">
			<button type="submit">Close plugin manager</button>
		</form>
		<BundledPluginManager management={lease.session.management} bind:autoConfirmRoutineChanges />
	{/if}
</dialog>

<style>
	dialog {
		width: min(48rem, calc(100vw - 2rem));
		max-height: calc(100vh - 2rem);
		overflow: auto;
		padding: 1.5rem;
		border: 1px solid hsl(var(--border));
		border-radius: 0.5rem;
		background: hsl(var(--background));
		color: hsl(var(--foreground));
	}

	dialog::backdrop {
		background: rgb(0 0 0 / 45%);
	}

	form {
		display: flex;
		justify-content: flex-end;
		margin-bottom: 1rem;
	}

	form button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}
</style>
