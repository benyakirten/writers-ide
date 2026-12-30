<script lang="ts">
	import { isTauri } from '@tauri-apps/api/core';
	import { listen } from '@tauri-apps/api/event';
	import { isMac } from '$lib/utils/misc';
	import { onMount, tick } from 'svelte';
	import { TooltipProvider } from '@writers-ide/components';
	import TooltipManager from '$lib/services/tooltip.svelte';
	import BundledPluginManager from '$lib/plugins/bundled/BundledPluginManager.svelte';
	import {
		acquireBundledApplicationSession,
		type BundledSessionLease,
	} from '$lib/plugins/bundled/bundled-application-session';
	import Editor from '$lib/editor/Editor.svelte';
	import { WorkspaceSettingsSlot } from '$lib/editor/workspace-settings.svelte';
	import {
		BUNDLED_BASIC_MENU_PLACEMENT_ID,
		BUNDLED_PROJECT_OUTLINE_PLACEMENT_ID,
		BUNDLED_REVISION_HISTORY_PLACEMENT_ID,
	} from '$lib/plugins/bundled/bundled-identities';
	import HorizontalBars, {
		HorizontalBarPosition,
	} from '$lib/editor/state/docking/horizontal-bar-state.svelte';
	import VerticalBars, {
		VerticalBarPosition,
	} from '$lib/editor/state/docking/vertical-bar-state.svelte';
	import TransferHandler from '$lib/editor/state/docking/bar-transfer-handler.svelte';
	import { isDesktopSaveTrial } from '$lib/editor/project-workspace-trial/desktop-mode';

	import Shortcuts from '$lib/services/shortcuts.svelte';
	import TabRegistry from '$lib/editor/state/tabs/tab-state-registry.svelte';
	import ProseMirrorView from '$lib/editor/prosemirror/view/ProseMirrorView.svelte';
	import tabState from '$lib/editor/state/tabs/tab-state.svelte';
	import { builtInShortcuts } from './shortcuts';

	import type { CloseVerificationPhase } from '$lib/plugins/session/session-close-verification';

	const managedStartup = import.meta.env.MODE === 'session-close-safety';
	let closePhase = $state<CloseVerificationPhase>('idle');
	let cancelClose = $state<(() => void) | undefined>();
	let confirmDiscard = $state<(() => void) | undefined>();

	let lease = $state.raw<BundledSessionLease | null>(null);
	let startupError = $state('');
	let showProjectTrial = $state(false);
	let localProjectsAvailable = $state(false);
	let desktopProject = $state(false);
	let manuscriptMergeTrial = $state(false);
	let projectChapterEditor = $state(false);
	let manuscriptPaginationTrial = $state(false);
	let pagedChapterTrial = $state(false);
	let pagedNeighborTrial = $state(false);
	let gitUndoTrial = $state(false);
	let boundedPageTrial = $state(false);
	const projectSettings = new WorkspaceSettingsSlot();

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
			const { requireManagedWorkspace } =
				await import('$lib/plugins/session/session-startup-client');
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
			const verification = verify
				? await import('$lib/plugins/session/session-close-verification')
				: null;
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
		const nativeDesktop = isTauri();
		const localProjectMode =
			!managedStartup &&
			!nativeManaged &&
			!isDesktopSaveTrial() &&
			(nativeDesktop || Reflect.get(window, '__writersIdeLocalProjects') === true);
		// Only browser fixtures may select an older editor or the unbounded comparison.
		const browserProjectFixture = localProjectMode && !nativeDesktop;
		const developmentProject = import.meta.env.DEV && browserProjectFixture;
		const gitUndoEnabled =
			localProjectMode &&
			(nativeDesktop || Reflect.get(window, '__writersIdeGitUndoTrial') === true);
		const pending =
			managedStartup !== nativeManaged
				? Promise.reject(new Error('Workspace startup build mode does not match native mode'))
				: managedStartup
					? acquire()
					: acquireBundledApplicationSession({ gitUndoTrial: gitUndoEnabled });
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
						(!nativeDesktop &&
							new URLSearchParams(window.location.search).get('project-workspace-trial') === '1'));
				localProjectsAvailable = localProjectMode;
				desktopProject = nativeDesktop;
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
					browserProjectFixture && Reflect.get(window, '__writersIdeManuscriptMergeTrial') === true;
				projectChapterEditor =
					browserProjectFixture && Reflect.get(window, '__writersIdeProjectChapterEditor') === true;
				manuscriptPaginationTrial =
					developmentProject &&
					Reflect.get(window, '__writersIdeManuscriptPaginationTrial') === true;
				gitUndoTrial = gitUndoEnabled;
				if (gitUndoTrial) {
					const right = VerticalBarPosition.InlineEnd;
					const revisions = VerticalBars.add({ width: 220 }, right);
					TransferHandler.append(right, revisions.id, BUNDLED_REVISION_HISTORY_PLACEMENT_ID);
				}
				boundedPageTrial =
					gitUndoTrial &&
					(nativeDesktop || Reflect.get(window, '__writersIdeBoundedPageTrial') === true);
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

	type SettingsTab = 'general' | 'plugins';
	let settingsDialog: HTMLDialogElement;
	let settingsOpen = $state(false);
	let settingsTab = $state<SettingsTab>('general');
	let autoConfirmRoutineChanges = $state(false);
	let settingsLauncher: HTMLElement | undefined;

	async function openSettings(launcher?: HTMLElement): Promise<void> {
		if (!lease || startupError || settingsOpen) {
			return;
		}
		const focused = document.activeElement;
		settingsLauncher = launcher ?? (focused instanceof HTMLElement ? focused : undefined);
		settingsTab = 'general';
		settingsOpen = true;
		await tick();
		settingsDialog.showModal();
		settingsDialog.querySelector<HTMLElement>('#settings-general-tab')?.focus();
	}

	function closeSettings(): void {
		settingsOpen = false;
		settingsLauncher?.focus();
		settingsLauncher = undefined;
	}

	function settingsShortcut(event: KeyboardEvent): void {
		const modifier = isMac() ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
		if (
			modifier &&
			event.key === ',' &&
			!event.shiftKey &&
			!event.altKey &&
			!event.isComposing &&
			!event.defaultPrevented
		) {
			event.preventDefault();
			void openSettings();
		}
	}

	function navigateSettingsTabs(event: KeyboardEvent): void {
		let next: SettingsTab;
		switch (event.key) {
			case 'ArrowLeft':
			case 'ArrowRight':
				next = settingsTab === 'general' ? 'plugins' : 'general';
				break;
			case 'Home':
				next = 'general';
				break;
			case 'End':
				next = 'plugins';
				break;
			default:
				return;
		}
		event.preventDefault();
		settingsTab = next;
		settingsDialog.querySelector<HTMLElement>(`#settings-${next}-tab`)?.focus();
	}

	onMount(() => {
		if (Reflect.get(window, '__writersIdeNativeProjectFileMenu') !== true) {
			return;
		}
		let stopped = false;
		let unlisten: (() => void) | undefined;
		void listen('workspace-settings-requested', () => {
			void openSettings();
		})
			.then((stop) => {
				if (stopped) {
					stop();
				} else {
					unlisten = stop;
				}
			})
			.catch((error: unknown) => console.warn('Native Settings menu unavailable', error));
		return () => {
			stopped = true;
			unlisten?.();
		};
	});
</script>

<svelte:window onkeydown={settingsShortcut} />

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
			onsettings={openSettings}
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
				revisionHistorySlot={lease.session.revisionHistorySlot}
				settingsSlot={projectSettings}
				{manuscriptMergeTrial}
				{projectChapterEditor}
				{manuscriptPaginationTrial}
				{pagedChapterTrial}
				{pagedNeighborTrial}
				{gitUndoTrial}
				{boundedPageTrial}
				{desktopProject}
			/>
		{/if}
	{:catch}
		<p role="alert">Could not load the project workspace.</p>
	{/await}
{/snippet}

<dialog bind:this={settingsDialog} aria-label="Settings" onclose={closeSettings}>
	{#if settingsOpen && lease}
		<header class="settings-header">
			<h1>Settings</h1>
			<form method="dialog" class="settings-close">
				<button type="submit">Close Settings</button>
			</form>
		</header>
		<div role="tablist" aria-label="Settings sections">
			<button
				type="button"
				role="tab"
				id="settings-general-tab"
				aria-controls="settings-general"
				aria-selected={settingsTab === 'general'}
				tabindex={settingsTab === 'general' ? 0 : -1}
				onkeydown={navigateSettingsTabs}
				onclick={() => (settingsTab = 'general')}>General</button
			>
			<button
				type="button"
				role="tab"
				id="settings-plugins-tab"
				aria-controls="settings-plugins"
				aria-selected={settingsTab === 'plugins'}
				tabindex={settingsTab === 'plugins' ? 0 : -1}
				onkeydown={navigateSettingsTabs}
				onclick={() => (settingsTab = 'plugins')}>Plugins</button
			>
		</div>
		<div
			role="tabpanel"
			id="settings-general"
			tabindex="0"
			aria-labelledby="settings-general-tab"
			hidden={settingsTab !== 'general'}
		>
			{#if settingsTab === 'general'}
				{#if projectSettings.content}
					{@render projectSettings.content.general()}
				{:else}
					<p>No project settings are available in this workspace.</p>
				{/if}
			{/if}
		</div>
		<div
			role="tabpanel"
			id="settings-plugins"
			tabindex="0"
			aria-labelledby="settings-plugins-tab"
			hidden={settingsTab !== 'plugins'}
		>
			<BundledPluginManager management={lease.session.management} bind:autoConfirmRoutineChanges />
			{@render projectSettings.content?.plugins()}
		</div>
	{/if}
</dialog>

<style>
	dialog {
		box-sizing: border-box;
		width: 70vw;
		height: 78vh;
		max-width: calc(100vw - 2rem);
		max-height: calc(100vh - 2rem);
		overflow: hidden;
		padding: 1.5rem;
		border: 1px solid hsl(var(--border));
		border-radius: 0.5rem;
		background: hsl(var(--background));
		color: hsl(var(--foreground));
	}

	dialog[open] {
		display: flex;
		flex-direction: column;
	}

	@media (max-width: 600px) {
		dialog {
			width: calc(100vw - 2rem);
			padding: 1rem;
		}
	}

	[role='tabpanel'] {
		flex: 1;
		min-height: 0;
		overflow: auto;
		overscroll-behavior: contain;
	}

	dialog::backdrop {
		background: rgb(0 0 0 / 45%);
	}

	.settings-header,
	[role='tablist'] {
		display: flex;
		flex-shrink: 0;
		align-items: baseline;
		gap: 0.75rem;
		margin-bottom: 1rem;
	}

	.settings-header {
		justify-content: space-between;
	}

	[role='tab'][aria-selected='true'] {
		text-decoration: underline;
	}

	.settings-close button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}
</style>
