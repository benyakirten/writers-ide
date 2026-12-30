<script lang="ts">
	import type { ElementAction, InsertElementsSlot } from './insert-elements.svelte';

	const {
		slot,
		locked,
		run,
	}: {
		slot?: InsertElementsSlot;
		locked: boolean;
		run: (action: ElementAction) => void;
	} = $props();
	const panel = $derived(slot?.panel);
</script>

{#if panel}
	{#key panel}
		{@const registration = panel}
		{@const Toolbar = registration.component}
		<Toolbar
			{locked}
			onAction={(action) => {
				if (slot?.panel === registration && !locked) {
					run(action);
				}
			}}
		/>
	{/key}
{/if}
