<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { TooltipProvider, type DropdownMenuGroup } from '@writers-ide/components';
	import type { OutlineAction } from '$lib/editor/local-project/outline/project-outline.svelte';
	import type { CommitHistoryAccess } from '$lib/editor/local-project/revision-history/commit-history';
	import Editor from '$lib/editor/Editor.svelte';
	import {
		BUNDLED_BASIC_MENU_PLACEMENT_ID,
		BUNDLED_PROJECT_OUTLINE_PLACEMENT_ID,
		BUNDLED_TRIAL_COMMIT_HISTORY_PLACEMENT_ID,
	} from '$lib/plugins/bundled/bundled-identities';
	import HorizontalBars, {
		HorizontalBarPosition,
	} from '$lib/editor/state/docking/horizontal-bar-state.svelte';
	import VerticalBars, {
		VerticalBarPosition,
	} from '$lib/editor/state/docking/vertical-bar-state.svelte';
	import TransferHandler from '$lib/editor/state/docking/bar-transfer-handler.svelte';
	import TooltipManager from '$lib/services/tooltip.svelte';
	import BundledPluginManager from '$lib/plugins/bundled/BundledPluginManager.svelte';
	import {
		acquireBundledApplicationSession,
		type BundledSessionLease,
	} from '$lib/plugins/bundled/bundled-application-session';
	import '../../../src/app.css';
	import PaginatedProjectChapterFixture, {
		type RestartGraphProbe,
	} from './PaginatedProjectChapterFixture.svelte';
	import GitTrialCommitHistory from './GitTrialCommitHistory.svelte';

	const {
		check = false,
		contiguous = false,
		restartPhase,
		scalingChapters,
		cooperativeOpen = false,
		recordMode,
		stagedSwitch,
		manualRepeat = false,
		manualClipboard = false,
	}: {
		check?: boolean;
		contiguous?: boolean;
		restartPhase?: 'write' | 'read';
		scalingChapters?: number;
		cooperativeOpen?: boolean;
		recordMode?: 'sync' | 'cooperative';
		stagedSwitch?: 'sync' | 'cooperative' | 'viewport' | 'viewport-restart';
		manualRepeat?: boolean;
		manualClipboard?: boolean;
	} = $props();
	const automated = $derived(check || restartPhase !== undefined || scalingChapters !== undefined);
	let workbench = $state<HTMLDivElement>();
	const checkedVisits = new Map<string, Promise<void>>();
	let lease = $state.raw<BundledSessionLease>();
	let startupError = $state('');
	let manager: HTMLDialogElement;
	let showManager = $state(false);
	let launcher: HTMLButtonElement | undefined;
	let editorFocusTrigger: HTMLButtonElement | null = null;
	let restoreEditorFocus = false;
	let manuscript = $state<ReturnType<typeof PaginatedProjectChapterFixture>>();
	let closeDialog: HTMLDialogElement;

	const navigation = $derived(manuscript?.projectNavigation());
	const historyAccess: CommitHistoryAccess = {
		read: () => ({ history: manuscript?.commitHistory(), busy: navigation?.busy ?? false }),
		visit: (id) => {
			const pending = manuscript?.visitRevision(id);
			if ((restartPhase || scalingChapters) && pending) {
				checkedVisits.set(id, pending);
			}
		},
	};
	const projectMenu: DropdownMenuGroup[] = $derived([
		{
			items: [
				{
					id: 'open-project',
					label: 'Open Project…',
					disabled: automated || !navigation || navigation.busy || navigation.loaded,
					onselect: () => void manuscript?.openProjectCopy(),
				},
				{
					id: 'close-project',
					label: 'Close Project',
					disabled: automated || !navigation?.loaded || navigation.busy,
					onselect: () => void requestClose(),
				},
			],
		},
	]);

	function historyRegion(): HTMLElement {
		const region = workbench?.querySelector<HTMLElement>('section[aria-label="Commit History"]');
		if (!region) {
			throw new Error('The Commit History toolbar was not mounted.');
		}
		return region;
	}

	const restartGraph: RestartGraphProbe = {
		async verify({ revisions, active, saved }) {
			await tick();
			const region = historyRegion();
			const rows = region.querySelectorAll<HTMLElement>('[data-revision]');
			if (rows.length !== revisions.length) {
				throw new Error('The graph did not render every retained revision.');
			}
			for (const revision of revisions) {
				const row = region.querySelector<HTMLElement>(
					`[data-revision="${CSS.escape(revision.id)}"]`,
				);
				const badges = [...(row?.querySelectorAll('.badge') ?? [])].map(
					(badge) => badge.textContent,
				);
				if (
					!row ||
					(row.dataset.parentRevision ?? null) !== revision.parent ||
					badges.includes('Current') !== (revision.id === active) ||
					badges.includes('Saved') !== (revision.id === saved) ||
					!row.querySelector('svg path')
				) {
					throw new Error(
						`The graph did not render the expected links and labels for ${revision.title}.`,
					);
				}
			}
		},
		async visit(id) {
			const button = historyRegion().querySelector<HTMLButtonElement>(
				`[data-revision="${CSS.escape(id)}"] button`,
			);
			if (!button || button.getAttribute('aria-disabled') === 'true') {
				throw new Error('The retained revision could not be selected in the graph.');
			}
			checkedVisits.delete(id);
			button.click();
			const pending = checkedVisits.get(id);
			if (!pending) {
				throw new Error('Selecting a graph row did not request a revision visit.');
			}
			checkedVisits.delete(id);
			await pending;
		},
	};

	function clickOutlineChapter(id: string): void {
		const button = workbench?.querySelector<HTMLButtonElement>(
			`[aria-label="Project outline"] [data-chapter-id="${CSS.escape(id)}"] button`,
		);
		if (!button || button.disabled) {
			throw new Error('The outline chapter could not be selected.');
		}
		button.click();
	}

	function onOutlineAction(action: OutlineAction): void {
		if (action.kind === 'navigate') {
			manuscript?.navigateToChapter(action.id);
		}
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
		editorFocusTrigger = null;
		if (target instanceof Element && manuscript?.draftHasFocus()) {
			editorFocusTrigger = target.closest('button');
		}
	}

	function forgetPointerFocus(): void {
		editorFocusTrigger = null;
	}

	function openManager(button: HTMLButtonElement): void {
		launcher = button;
		restoreEditorFocus = editorFocusTrigger === button;
		editorFocusTrigger = null;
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
		let disconnectOutline: (() => void) | undefined;
		void acquireBundledApplicationSession({
			trialCommitHistory: { access: historyAccess, component: GitTrialCommitHistory },
		})
			.then(async (acquired) => {
				if (disposed) {
					await acquired.release();
				} else {
					const top = HorizontalBarPosition.WindowBlockStart;
					const bar = HorizontalBars.add({}, top);
					TransferHandler.append(top, bar.id, BUNDLED_BASIC_MENU_PLACEMENT_ID);
					const left = VerticalBarPosition.InlineStart;
					const outline = VerticalBars.add({ width: 260 }, left);
					TransferHandler.append(left, outline.id, BUNDLED_PROJECT_OUTLINE_PLACEMENT_ID);
					disconnectOutline = acquired.session.outlineSlot.connect(() => ({
						projectLoaded: navigation?.loaded ?? false,
						projectMenu,
						chapters: navigation?.chapters ?? [],
						currentId: navigation?.currentId,
						locked: !navigation?.loaded || navigation.busy,
						organize: false,
						onAction: onOutlineAction,
					}));
					const right = VerticalBarPosition.InlineEnd;
					const history = VerticalBars.add({ width: 260 }, right);
					TransferHandler.append(right, history.id, BUNDLED_TRIAL_COMMIT_HISTORY_PLACEMENT_ID);
					lease = acquired;
				}
			})
			.catch((error) => {
				startupError = error instanceof Error ? error.message : String(error);
			});
		return () => {
			disposed = true;
			disconnectOutline?.();
			void lease?.release();
		};
	});
</script>

<svelte:window onpointerdowncapture={rememberPointerFocus} onkeydowncapture={forgetPointerFocus} />

{#if startupError}
	<p role="alert">{startupError}</p>
{:else if lease}
	<div class="workbench" bind:this={workbench}>
		<TooltipProvider manager={TooltipManager} renderPointer={false}>
			<Editor>
				{#snippet workspaceControls()}
					<button type="button" onclick={(event) => openManager(event.currentTarget)}
						>Plugins</button
					>
				{/snippet}
				{#snippet projectWorkspace()}
					<section class="trial-workspace" aria-label="Git trial workspace">
						<PaginatedProjectChapterFixture
							bind:this={manuscript}
							inWorkspace
							marked
							repair
							gitTrial
							chooseCopy={!automated}
							checkCopy={check}
							checkTrial={automated}
							{contiguous}
							{restartPhase}
							{scalingChapters}
							{cooperativeOpen}
							{recordMode}
							{stagedSwitch}
							{manualRepeat}
							{manualClipboard}
							scalingJump={scalingChapters ? clickOutlineChapter : undefined}
							restartGraph={restartPhase || scalingChapters ? restartGraph : undefined}
						/>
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
</style>
