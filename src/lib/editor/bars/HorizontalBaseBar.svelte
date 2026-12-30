<script lang="ts">
	import { onMount } from 'svelte';
	import { BUNDLED_BASIC_MENU_PLACEMENT_ID } from '$lib/plugins/bundled/bundled-identities';
	import TransferHandler from '../state/docking/bar-transfer-handler.svelte';
	import FloaterBarState from '../state/docking/floater-state.svelte';
	import HorizontalBarState, {
		HorizontalBarPosition,
	} from '../state/docking/horizontal-bar-state.svelte';
	import VerticalBarState, {
		VerticalBarPosition,
	} from '../state/docking/vertical-bar-state.svelte';

	let {
		onsettings,
		sampleControls = true,
	}: {
		onsettings?: (launcher: HTMLButtonElement) => void;
		sampleControls?: boolean;
	} = $props();

	onMount(() => {
		if (sampleControls) {
			const position = HorizontalBarPosition.WindowBlockStart;
			const bar = HorizontalBarState.add({}, position);
			TransferHandler.append(position, bar.id, BUNDLED_BASIC_MENU_PLACEMENT_ID);
		}
	});
</script>

<div class="base-bar">
	{#if onsettings}
		<button type="button" onclick={(event) => onsettings?.(event.currentTarget)}>Settings</button>
	{/if}
	{#if sampleControls}
		<button onclick={() => HorizontalBarState.add({}, HorizontalBarPosition.WindowBlockStart)}
			>Add horizontal bar
		</button>
		<button onclick={() => VerticalBarState.add({}, VerticalBarPosition.InlineStart)}
			>Add vertical bar
		</button>
		<button onclick={() => FloaterBarState.add()}>Add floater bar</button>
	{/if}
</div>

<style>
	.base-bar {
		height: min-content;
		padding: 8px;
		border-bottom: 1px solid black;
	}
</style>
