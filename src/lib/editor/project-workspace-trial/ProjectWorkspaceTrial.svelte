<script lang="ts">
	import { onDestroy, tick } from 'svelte';
	import tabState from '../state/tab-state.svelte';
	import tabRegistry from '../state/tab-state-registry.svelte';
	import SampleProjectTab from './SampleProjectTab.svelte';

	const trialId = 'project-workspace-trial';
	let disposeTab = $state.raw<(() => void) | undefined>();
	const active = $derived(tabState.active === trialId);
	let launcher = $state<HTMLButtonElement>();
	let closeButton = $state<HTMLButtonElement>();

	async function showSample(): Promise<void> {
		if (!disposeTab) {
			const [, deregister] = tabRegistry.register({ component: SampleProjectTab }, trialId);
			const remove = tabState.create(trialId, trialId);
			disposeTab = () => {
				remove();
				deregister();
			};
		}
		tabState.activate(trialId);
		await tick();
		closeButton?.focus();
	}

	function removeSample(): void {
		disposeTab?.();
		disposeTab = undefined;
	}

	async function closeSample(): Promise<void> {
		removeSample();
		await tick();
		launcher?.focus();
	}

	onDestroy(removeSample);
</script>

<div class="trial-controls">
	{#if !active}
		<button type="button" bind:this={launcher} onclick={showSample}>
			{disposeTab ? 'Show sample project preview' : 'Open sample project preview'}
		</button>
	{/if}
	{#if disposeTab}
		<button type="button" bind:this={closeButton} onclick={closeSample}>
			Close sample project preview
		</button>
	{/if}
</div>

<style>
	.trial-controls {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
		padding: 0.5rem;
	}

	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}
</style>
