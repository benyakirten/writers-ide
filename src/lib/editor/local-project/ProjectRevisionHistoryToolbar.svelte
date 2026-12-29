<script lang="ts">
	import ProjectRevisionHistory from './ProjectRevisionHistory.svelte';
	import type { ProjectRevisionHistorySlot } from './project-revision-history.svelte';

	const { slot }: { slot: ProjectRevisionHistorySlot } = $props();
	const history = $derived(slot.props);
</script>

{#if history}
	<ProjectRevisionHistory {...history} />
{:else}
	<span>No project open</span>
{/if}
