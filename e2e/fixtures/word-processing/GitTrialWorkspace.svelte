<script lang="ts">
	import { onMount } from 'svelte';
	import { TooltipProvider, type DropdownMenuGroup } from '@writers-ide/components';
	import type { OutlineAction } from '$lib/editor/local-project/project-outline.svelte';
	import type { CommitHistoryProps } from '$lib/editor/local-project/commit-history';
	import { ProjectPresentationSlot } from '$lib/editor/local-project/presentation-slot.svelte';
	import Editor from '$lib/editor/Editor.svelte';
	import { BUNDLED_BASIC_MENU_PLACEMENT_ID } from '$lib/plugins/bundled-identities';
	import HorizontalBars, {
		HorizontalBarPosition,
	} from '$lib/editor/state/horizontal-bar-state.svelte';
	import TransferHandler from '$lib/editor/state/bar-transfer-handler.svelte';
	import TooltipManager from '$lib/services/tooltip.svelte';
	import BundledPluginManager from '$lib/plugins/BundledPluginManager.svelte';
	import {
		acquireBundledApplicationSession,
		type BundledSessionLease,
	} from '$lib/plugins/bundled-application-session';
	import '../../../src/app.css';
	import PaginatedProjectChapterFixture from './PaginatedProjectChapterFixture.svelte';
	import GitTrialCommitHistory from './GitTrialCommitHistory.svelte';

	const { check = false, contiguous = false }: { check?: boolean; contiguous?: boolean } = $props();
	let lease = $state.raw<BundledSessionLease>();
	let startupError = $state('');
	let manager: HTMLDialogElement;
	let showManager = $state(false);
	let launcher: HTMLButtonElement | undefined;
	let editorFocusTrigger: HTMLButtonElement | undefined;
	let restoreEditorFocus = false;
	let manuscript = $state<ReturnType<typeof PaginatedProjectChapterFixture>>();
	let closeDialog: HTMLDialogElement;
	const outlinePanel = $derived(lease?.session.outlineSlot.panel);
	const navigation = $derived(manuscript?.projectNavigation());
	const historySlot = new ProjectPresentationSlot<CommitHistoryProps>();
	const historyPanel = $derived(historySlot.panel);
	const history = $derived(manuscript?.commitHistory());
	const projectMenu: DropdownMenuGroup[] = $derived([
		{
			items: [
				{
					id: 'open-project',
					label: 'Open Project…',
					disabled: check || !navigation || navigation.busy || navigation.loaded,
					onselect: () => void manuscript?.openProjectCopy(),
				},
				{
					id: 'close-project',
					label: 'Close Project',
					disabled: check || !navigation?.loaded || navigation.busy,
					onselect: () => void requestClose(),
				},
			],
		},
	]);

	function onOutlineAction(action: OutlineAction): void {
		if (action.kind === 'navigate') {
			manuscript?.navigateToChapter(action.id);
		}
	}

	function visitRevision(id: string): void {
		manuscript?.visitRevision(id);
	}

	async function requestClose(): Promise<void> {
		if ((await manuscript?.closeProjectCopy()) === 'confirm' && !closeDialog.open) {
			closeDialog.showModal();
		}
	}

	function discardCopy(): void {
		closeDialog.close();
		void manuscript?.closeProjectCopy(true);
	}

	function rememberPointerFocus(event: PointerEvent): void {
		const target = event.target;
		editorFocusTrigger =
			target instanceof Element && manuscript?.draftHasFocus()
				? (target.closest('button') ?? undefined)
				: undefined;
	}

	function forgetPointerFocus(): void {
		editorFocusTrigger = undefined;
	}

	function openManager(button: HTMLButtonElement): void {
		launcher = button;
		restoreEditorFocus = editorFocusTrigger === button;
		editorFocusTrigger = undefined;
		showManager = true;
		manager.showModal();
	}

	function closeManager(): void {
		showManager = false;
		if (!restoreEditorFocus || !manuscript?.focusDraft()) {
			launcher?.focus();
		}
		restoreEditorFocus = false;
	}

	onMount(() => {
		let disposed = false;
		void acquireBundledApplicationSession({
			trialCommitHistory: { slot: historySlot, component: GitTrialCommitHistory },
		})
			.then(async (acquired) => {
				if (disposed) {
					await acquired.release();
				} else {
					const top = HorizontalBarPosition.WindowBlockStart;
					const bar = HorizontalBars.add({}, top);
					TransferHandler.append(top, bar.id, BUNDLED_BASIC_MENU_PLACEMENT_ID);
					lease = acquired;
				}
			})
			.catch((error) => {
				startupError = error instanceof Error ? error.message : String(error);
			});
		return () => {
			disposed = true;
			void lease?.release();
		};
	});
</script>

<svelte:window onpointerdowncapture={rememberPointerFocus} onkeydowncapture={forgetPointerFocus} />

{#if startupError}
	<p role="alert">{startupError}</p>
{:else if lease}
	<div class="workbench">
		<TooltipProvider manager={TooltipManager} renderPointer={false}>
			<Editor onplugins={openManager}>
				{#snippet projectWorkspace()}
					<section class="trial-workspace" aria-label="Git trial workspace">
						{#if outlinePanel}
							{@const Panel = outlinePanel.component}
							<aside aria-label="Project sidebar">
								<Panel
									projectLoaded={navigation?.loaded ?? false}
									{projectMenu}
									chapters={navigation?.chapters ?? []}
									currentId={navigation?.currentId}
									locked={!navigation?.loaded || navigation.busy}
									organize={false}
									onAction={onOutlineAction}
								/>
							</aside>
						{/if}
						<PaginatedProjectChapterFixture
							bind:this={manuscript}
							inWorkspace
							marked
							repair
							gitTrial
							chooseCopy={!check}
							checkCopy={check}
							checkTrial={check}
							{contiguous}
						/>
						{#if historyPanel}
							{@const Panel = historyPanel.component}
							<aside class="history-pane" aria-label="History sidebar">
								<Panel {history} busy={navigation?.busy ?? false} onVisit={visitRevision} />
							</aside>
						{/if}
					</section>
				{/snippet}
			</Editor>
		</TooltipProvider>
	</div>
{:else}
	<p>Starting the trial workspace…</p>
{/if}

<dialog bind:this={closeDialog} aria-labelledby="trial-close-heading">
	<h2 id="trial-close-heading">Close with unsaved edits?</h2>
	<p>Closing deletes the temporary copy and its history. Your original project is unchanged.</p>
	<form method="dialog">
		<button>Stay Open</button>
		<button type="button" onclick={discardCopy}>Discard Unsaved Edits</button>
	</form>
</dialog>

<dialog bind:this={manager} aria-label="Plugin manager" onclose={closeManager}>
	{#if showManager && lease}
		<form method="dialog"><button>Close plugin manager</button></form>
		<BundledPluginManager management={lease.session.management} />
	{/if}
</dialog>

<style>
	:global(body) {
		margin: 0;
	}
	.workbench {
		block-size: 100dvh;
		display: flex;
		flex-direction: column;
	}
	.trial-workspace {
		display: flex;
		flex: 1;
		min-block-size: 0;
		min-inline-size: 0;
	}
	.trial-workspace aside {
		inline-size: min(18rem, 31%);
		flex: none;
		overflow: auto;
		border-inline-end: 1px solid hsl(var(--border));
	}
	.trial-workspace .history-pane {
		inline-size: min(17rem, 24%);
		border-inline-end: 0;
		border-inline-start: 1px solid hsl(var(--border));
	}
</style>
