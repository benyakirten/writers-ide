<script lang="ts">
	import { SortableContext } from '@dnd-kit-svelte/sortable';

	import TabRegistry from './state/tabs/tab-state-registry.svelte';
	import TabState from './state/tabs/tab-state.svelte';
	import Tab from './Tab.svelte';

	const visibleWindows = $derived(
		TabState.windows.filter((window) => TabRegistry.isVisible(window.name)),
	);
	const visibleWindowIds = $derived(visibleWindows.map((window) => window.id));
</script>

<div class="main-view">
	<SortableContext items={visibleWindowIds}>
		{#each TabState.windows as { name, id, data }, index (id)}
			{#if TabRegistry.isVisible(name)}
				{@const Component = TabRegistry.get(name)}
				<Tab {id} {index} {Component} {data} plugin={TabRegistry.items[name]?.plugin} />
			{/if}
		{/each}
	</SortableContext>
</div>

<style>
	.main-view {
		min-height: 0;
		min-width: 0;
		display: flex;
		flex: 1;
	}
</style>
