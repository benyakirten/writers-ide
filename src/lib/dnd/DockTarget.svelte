<script lang="ts">
	import type { ComponentProps } from 'svelte';
	import { useDndContext } from '@dnd-kit-svelte/core';
	import { DockTarget } from '@writers-ide/layout';
	import TransferHandler, {
		type DockDragSource,
	} from '$lib/editor/state/docking/bar-transfer-handler.svelte';
	import { isSameItemPosition } from './dock-feedback';

	let props: Omit<ComponentProps<typeof DockTarget>, 'controller'> = $props();
	const context = $derived(useDndContext());
	const source = $derived(context.active?.data?.source as DockDragSource | undefined);
	const disabled = $derived(props.disabled || isSameItemPosition(source, props.target));
</script>

<DockTarget {...props} controller={TransferHandler} {disabled} />
