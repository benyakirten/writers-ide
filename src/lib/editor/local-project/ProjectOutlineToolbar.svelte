<script lang="ts">
	import type { ProjectOutlineSlot } from './project-outline.svelte';

	const { slot }: { slot: ProjectOutlineSlot } = $props();
	const outline = $derived(slot.props);
	const Panel = $derived(slot.panel?.component);
</script>

{#if Panel && outline}
	<Panel {...outline} renameDraft={slot.renameDraft} />
{/if}
