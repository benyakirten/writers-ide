<script lang="ts">
	import { onDestroy, untrack } from 'svelte';
	import type { ManifestBrowserFixture } from './runtime';

	let { fixture }: { fixture: ManifestBrowserFixture } = $props();
	let summary = $state(untrack(() => fixture.summary()));
	function refresh() {
		summary = fixture.summary();
	}
	onDestroy(() => fixture.dispose());
</script>

<main>
	<h1>Manifest runtime application assembly</h1>
	<p>Trusted static entries. Generated Rust catalog. No native services or stylesheet loader.</p>
	<button onclick={refresh}>Refresh snapshots</button>
	<button
		onclick={() => {
			fixture.dispose();
			refresh();
		}}>Dispose owner</button
	>
	<output data-testid="manifest-summary">{JSON.stringify(summary)}</output>
</main>

<style>
	main {
		font-family: sans-serif;
	}
	output {
		display: block;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
</style>
