<script lang="ts">
	import { useDroppable, type UseDroppableArguments } from '@dnd-kit-svelte/core';
	import type { Snippet } from 'svelte';

	type DroppableProps = UseDroppableArguments & {
		children: Snippet<[ReturnType<typeof useDroppable>]>;
	};

	let { children, ...rest }: DroppableProps = $props();

	const droppable = useDroppable({
		get id() {
			return rest.id;
		},
		get disabled() {
			return rest.disabled;
		},
		get data() {
			return rest.data;
		},
		get resizeObserverConfig() {
			return rest.resizeObserverConfig;
		},
	});
</script>

<div bind:this={droppable.node.current}>
	{@render children(droppable)}
</div>
