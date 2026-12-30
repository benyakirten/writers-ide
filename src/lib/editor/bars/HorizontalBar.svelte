<script lang="ts">
	import DockDraggable from '$lib/dnd/DockDraggable.svelte';
	import DockTarget from '$lib/dnd/DockTarget.svelte';
	import Registry from '../state/docking/bar-item-registry.svelte';
	import * as m from '$lib/paraglide/messages';

	import {
		HorizontalBarPosition,
		type HorizontalBar,
	} from '../state/docking/horizontal-bar-state.svelte';
	import BarMenu from './BarMenu.svelte';
	import type { BarItemData } from '../state/docking/bar-items.svelte';
	import TransferHandler, {
		type BarTransferLocation,
	} from '../state/docking/bar-transfer-handler.svelte';
	import HorizontalItemRenderer from './HorizontalItemRenderer.svelte';
	import HorizontalBarState from '../state/docking/horizontal-bar-state.svelte';
	import type { MoveDetails } from './BarLocation.svelte';

	let {
		bar,
		position,
		index,
		items,
		canMoveForward,
	}: {
		bar: HorizontalBar;
		position: HorizontalBarPosition;
		index: number;
		items: BarItemData[];
		canMoveForward: boolean;
	} = $props();

	const visibleItemCount = $derived(items.filter((item) => Registry.isVisible(item.id)).length);
	let shouldInvert = $derived(HorizontalBarState.shouldInvert(position));
	let height = $derived(HorizontalBarState.height(bar, position));
	let resizeLabel = $derived.by(() =>
		position === HorizontalBarPosition.WindowBlockStart
			? m.resize_block_start_bar({ num: index + 1 })
			: m.resize_block_end_bar({ num: index + 1 }),
	);

	function determineMoveDetails(
		itemIndex: number,
		numItems: number,
		barIndex: number,
		canMoveForward: boolean,
	): MoveDetails {
		return {
			up: barIndex > 0,
			down: canMoveForward,
			left: itemIndex > 0,
			right: itemIndex < numItems - 1,
		};
	}

	function handleItemRelocate(to: BarTransferLocation, itemId: string) {
		TransferHandler.relocateItem(
			{
				location: position,
				barId: index,
				itemId,
			},
			to,
		);
	}

	function handleItemMove(
		direction: 'up' | 'down' | 'left' | 'right',
		itemId: string,
		itemIndex: number,
	) {
		if (direction === 'left' || direction === 'right') {
			TransferHandler.swap(
				{
					location: position,
					barId: index,
					itemId,
				},
				direction === 'left' ? itemIndex - 1 : itemIndex + 1,
			);
		} else {
			TransferHandler.nudge(
				{
					location: position,
					barId: index,
					itemId,
				},
				direction === 'up' ? -1 : 1,
			);
		}
	}
</script>

{#snippet resizeBar()}
	<button
		aria-label={resizeLabel}
		class="resize"
		onclick={() => HorizontalBarState.toggle(index, position)}
		onmousedowncapture={(event) => HorizontalBarState.startResize(bar.id, position, event.clientY)}
	></button>
{/snippet}

{#if items.length === 0 || visibleItemCount > 0}
	<DockDraggable source={{ kind: 'bar', location: position, barId: bar.id }} style="width: 100%">
		{#snippet children(handle)}
			<div class="horizontal-container">
				{#if shouldInvert}
					{@render resizeBar()}
				{/if}
				<div
					class="horizontal-slice"
					style:height={`${height}px`}
					style:overflow={height === 0 ? 'hidden' : 'auto'}
				>
					<DockTarget
						id={JSON.stringify(['bar-interior', position, bar.id])}
						target={{ kind: 'bar', location: position, barId: bar.id, index: items.length }}
						style="height: 100%; width: 100%"
					>
						<div class="bar-title">
							<BarMenu
								onminimize={() => HorizontalBarState.toggle(index, position)}
								onclose={() => HorizontalBarState.remove(index, position)}
								{handle}
								{position}
								{index}
								{canMoveForward}
							/>
						</div>
						<div class="items" style:--insertion-space={`${(visibleItemCount + 1) * 16}px`}>
							{#each items as item, itemIndex (item.id)}
								{#if Registry.isVisible(item.id)}
									{@const moveDetails = determineMoveDetails(
										itemIndex,
										items.length,
										index,
										canMoveForward,
									)}
									<DockTarget
										id={JSON.stringify(['bar-boundary', position, bar.id, itemIndex])}
										target={{ kind: 'bar', location: position, barId: bar.id, index: itemIndex }}
										style="width: 16px; min-width: 16px; height: 100%"
									/>
									<HorizontalItemRenderer
										barId={bar.id}
										{position}
										onremove={() => TransferHandler.remove(position, bar.id, item.id)}
										{moveDetails}
										onrelocate={(to) => handleItemRelocate(to, item.id)}
										onmove={(direction) => handleItemMove(direction, item.id, itemIndex)}
										{...item}
									/>
								{/if}
							{/each}
							<DockTarget
								id={JSON.stringify(['bar-boundary', position, bar.id, items.length])}
								target={{ kind: 'bar', location: position, barId: bar.id, index: items.length }}
								style="width: 16px; min-width: 16px; height: 100%"
							/>
						</div>
					</DockTarget>
				</div>
				{#if !shouldInvert}
					{@render resizeBar()}
				{/if}
			</div>
		{/snippet}
	</DockDraggable>
{/if}

<style>
	.horizontal-container {
		position: relative;
		display: grid;
		width: 100%;
	}
	.bar-title {
		position: absolute;
		top: 4px;
		right: 4px;
	}

	.resize {
		cursor: row-resize;
		z-index: 1;
		height: 4px;
		padding: 0;
		outline: none;
		border: none;
		background-color: #bbb;
	}

	.horizontal-slice {
		background-color: #f0f0f0;
		border: 1px solid black;
		position: relative;
		overflow: hidden;
		width: 100%;
	}

	.items {
		height: 100%;
		margin-top: 4px;
		display: flex;
	}
</style>
