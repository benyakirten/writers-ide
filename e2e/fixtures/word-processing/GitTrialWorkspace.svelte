<script lang="ts">
	import { onMount } from 'svelte';
	import { TooltipProvider } from '@writers-ide/components';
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

	const { check = false, contiguous = false }: { check?: boolean; contiguous?: boolean } = $props();
	let lease = $state.raw<BundledSessionLease>();
	let startupError = $state('');
	let manager: HTMLDialogElement;
	let showManager = $state(false);
	let launcher: HTMLButtonElement | undefined;

	function openManager(button: HTMLButtonElement): void {
		launcher = button;
		showManager = true;
		manager.showModal();
	}

	onMount(() => {
		let disposed = false;
		void acquireBundledApplicationSession()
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

{#if startupError}
	<p role="alert">{startupError}</p>
{:else if lease}
	<div class="workbench">
		<TooltipProvider manager={TooltipManager} renderPointer={false}>
			<Editor onplugins={openManager}>
				{#snippet projectWorkspace()}
					<PaginatedProjectChapterFixture
						marked
						repair
						gitTrial
						chooseCopy={!check}
						checkCopy={check}
						checkTrial={check}
						{contiguous}
						outlineSlot={lease?.session.outlineSlot}
					/>
				{/snippet}
			</Editor>
		</TooltipProvider>
	</div>
{:else}
	<p>Starting the trial workspace…</p>
{/if}

<dialog
	bind:this={manager}
	aria-label="Plugin manager"
	onclose={() => {
		showManager = false;
		launcher?.focus();
	}}
>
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
</style>
