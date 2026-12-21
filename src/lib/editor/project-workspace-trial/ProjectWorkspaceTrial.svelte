<script lang="ts">
	import { onDestroy, onMount, tick } from 'svelte';
	import tabState from '../state/tab-state.svelte';
	import tabRegistry from '../state/tab-state-registry.svelte';
	import { isDesktopSaveTrial } from './desktop-mode';
	import SampleProjectTab from './SampleProjectTab.svelte';

	const trialId = 'project-workspace-trial';
	const desktop = isDesktopSaveTrial();
	const closeDescription = $props.id();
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

	onMount(() => {
		if (desktop) {
			void showSample();
		}
	});
	onDestroy(removeSample);
</script>

{#if !desktop}
	<div class="trial-controls">
		{#if !active}
			<button type="button" bind:this={launcher} onclick={showSample}>
				{disposeTab ? 'Show sample project' : 'Open sample project'}
			</button>
		{/if}
		{#if disposeTab}
			<button
				type="button"
				bind:this={closeButton}
				aria-describedby={closeDescription}
				onclick={closeSample}
			>
				Close sample project
			</button>
			<span id={closeDescription}>Closing the sample discards its edits. Nothing is saved.</span>
		{/if}
	</div>
{/if}

<style>
	.trial-controls {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.5rem;
		padding: 0.5rem;
	}

	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}
</style>
