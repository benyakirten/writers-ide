<script lang="ts">
	import type { Snippet } from 'svelte';

	let { children, zIndex }: { children: Snippet; zIndex?: number } = $props();
</script>

<ul role="list" aria-live="polite" aria-atomic="true" style:z-index={zIndex}>
	{@render children()}
</ul>

<style>
	ul {
		position: absolute;
		top: var(--toast-top, 60px);
		left: var(--toast-left, 100px);
		display: grid;
		gap: 8px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
</style>
