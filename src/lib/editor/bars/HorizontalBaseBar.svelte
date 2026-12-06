<script lang="ts">
	import { BUNDLED_BASIC_MENU_PLACEMENT_ID } from '$lib/plugins/bundled-identities';
	import TransferHandler from '../state/bar-transfer-handler.svelte';
	import FloaterBarState from '../state/floater-state.svelte';
	import HorizontalBarState, { HorizontalBarPosition } from '../state/horizontal-bar-state.svelte';
	import VerticalBarState, { VerticalBarPosition } from '../state/vertical-bar-state.svelte';

	let { onplugins }: { onplugins?: (launcher: HTMLButtonElement) => void } = $props();

	const _ = HorizontalBarState.add({}, HorizontalBarPosition.WindowBlockStart);
	TransferHandler.append(
		HorizontalBarPosition.WindowBlockStart,
		0,
		BUNDLED_BASIC_MENU_PLACEMENT_ID,
	);
</script>

<div class="base-bar">
	{#if onplugins}
		<button onclick={(event) => onplugins?.(event.currentTarget)}>Plugins</button>
	{/if}
	<button onclick={() => HorizontalBarState.add({}, HorizontalBarPosition.WindowBlockStart)}
		>Add horizontal bar
	</button>
	<button onclick={() => VerticalBarState.add({}, VerticalBarPosition.InlineStart)}
		>Add vertical bar
	</button>
	<button onclick={() => FloaterBarState.add()}>Add floater bar</button>
</div>

<style>
	.base-bar {
		height: min-content;
		padding: 8px;
		border-bottom: 1px solid black;
	}
</style>
