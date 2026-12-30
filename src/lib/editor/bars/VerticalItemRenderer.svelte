<script lang="ts">
	import Registry from '$lib/editor/state/docking/bar-item-registry.svelte';
	import PluginPresentation from '$lib/plugins/presentation/PluginPresentation.svelte';
	import DockDraggable from '$lib/dnd/DockDraggable.svelte';
	import LocaleManager from '$lib/services/locale-manager.svelte';
	import TabState from '$lib/editor/state/tabs/tab-state.svelte';
	import { schema } from '$lib/editor/prosemirror/view/schema';
	import ProseMirrorEventBus from '$lib/editor/state/event-bus.svelte';
	import { SelectionUtilities } from '$lib/editor/prosemirror/view/selection';
	import { ActionUtilities } from '$lib/editor/prosemirror/view/actions';
	import VerticalBarState from '$lib/editor/state/docking/vertical-bar-state.svelte';
	import FloaterBarState from '$lib/editor/state/docking/floater-state.svelte';
	import HorizontalBarState from '$lib/editor/state/docking/horizontal-bar-state.svelte';
	import type { BarItemData } from '$lib/editor/state/docking/bar-items.svelte';
	import ErrorComponent from '$lib/editor/prosemirror/menu/ErrorComponent.svelte';
	import type { BarTransferLocation } from '$lib/editor/state/docking/bar-transfer-handler.svelte';
	import ItemRendererMenu from './ItemRendererMenu.svelte';
	import type { MoveDetails } from './BarLocation.svelte';
	import Editors from '../prosemirror/prose-mirror-editor.svelte';

	let {
		id,
		barId,
		Component,
		size,
		title,
		position,
		moveDetails,
		onremove,
		onmove,
		onrelocate,
	}: {
		id: string;
		barId: string;
		Component: BarItemData['Component'];
		size: BarItemData['size'];
		title: string;
		position: BarTransferLocation;
		moveDetails: MoveDetails;
		onremove: () => void;
		onrelocate: (to: BarTransferLocation) => void;
		onmove: (direction: 'up' | 'down' | 'left' | 'right') => void;
	} = $props();

	const plugin = $derived(Registry.items[id]?.vertical.plugin);
</script>

{#if Registry.isVisible(id)}
	<div class="renderer" style:--size={size}>
		<DockDraggable
			source={{ kind: 'item', location: position, barId, itemId: id }}
			label={`Drag ${title}`}
			style="height: 100%"
		>
			{#snippet children(handle)}
				<ItemRendererMenu
					{handle}
					{moveDetails}
					{title}
					{onremove}
					{position}
					{onmove}
					{onrelocate}
				/>
				<div class="component">
					{#if plugin}
						<PluginPresentation presentation={plugin} />
					{:else if Component}
						<Component
							proseMirror={{
								actions: ActionUtilities,
								selections: SelectionUtilities,
								eventBus: ProseMirrorEventBus,
								schema,
								editors: Editors,
							}}
							bars={{
								vertical: VerticalBarState,
								horizontal: HorizontalBarState,
								floater: FloaterBarState,
							}}
							tabs={TabState}
							locale={LocaleManager.locale}
						/>
					{:else}
						<ErrorComponent />
					{/if}
				</div>
			{/snippet}
		</DockDraggable>
	</div>
{/if}

<style>
	.renderer {
		margin: 20px 0;
		height: calc(var(--size) * 33%);
		width: 100%;

		&:last-child {
			margin-bottom: 0;
		}
	}

	.component {
		height: 100%;
		border-top: 1px solid black;
	}
</style>
