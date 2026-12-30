<script lang="ts">
	import { onMount } from 'svelte';
	import type { ProjectFileUpdateProps } from './project-file-updates';

	const { requestUpdate }: ProjectFileUpdateProps = $props();
	const INTERVAL_SECONDS = 5;

	onMount(() => {
		const timer = window.setInterval(requestUpdate, INTERVAL_SECONDS * 1_000);
		return () => window.clearInterval(timer);
	});
</script>
