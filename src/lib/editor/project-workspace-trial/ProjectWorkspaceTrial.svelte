<script lang="ts">
	import { onDestroy, onMount, tick } from 'svelte';
	import tabState from '../state/tabs/tab-state.svelte';
	import tabRegistry, { type TabComponent } from '../state/tabs/tab-state-registry.svelte';
	import {
		isDesktopManualTrial,
		isDesktopSaveTrial,
		isGitCatalogEditTrial,
		isGitCatalogTrial,
		isGitEditTrial,
		isGitInspectTrial,
	} from './desktop-mode';
	import type { DesktopProjectSnapshot, ManualProjectTabData } from './desktop-project';
	import type { GitCatalog, GitCatalogTabData } from './git-catalog';
	import type { GitInspection, GitInspectionTabData } from './git-inspection';
	import SampleProjectTab from './SampleProjectTab.svelte';

	const trialId = 'project-workspace-trial';
	const desktop = isDesktopSaveTrial();
	const manual = isDesktopManualTrial();
	const gitCatalog = isGitCatalogTrial();
	const gitCatalogEdit = isGitCatalogEditTrial();
	const gitEdit = isGitEditTrial();
	const gitSample = gitEdit || isGitInspectTrial();
	const closeDescription = $props.id();
	let disposeTab = $state.raw<(() => void) | undefined>();
	const active = $derived(tabState.active === trialId);
	let launcher = $state<HTMLButtonElement>();
	let closeButton = $state<HTMLButtonElement>();

	function showSample(manualSnapshot?: DesktopProjectSnapshot): Promise<void> {
		const data: ManualProjectTabData | undefined = manualSnapshot ? { manualSnapshot } : undefined;
		return showTrial(data);
	}

	function showGitSample(gitInspection: GitInspection): Promise<void> {
		const data: GitInspectionTabData = { gitInspection };
		return showTrial(data);
	}

	async function showGitCatalog(catalog: GitCatalog): Promise<void> {
		const { default: GitCatalogTab } = await import('./GitCatalogTab.svelte');
		const data: GitCatalogTabData = { catalog };
		await showTrial(data, GitCatalogTab);
	}

	async function showTrial(
		data?: ManualProjectTabData | GitInspectionTabData | GitCatalogTabData,
		component: TabComponent = SampleProjectTab,
	): Promise<void> {
		if (!disposeTab) {
			const [, deregister] = tabRegistry.register({ component }, trialId);
			const remove = tabState.create(trialId, trialId, data);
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
		if (desktop && !manual && !gitSample && !gitCatalog) {
			void showSample();
		}
	});
	onDestroy(removeSample);
</script>

{#if gitCatalog}
	<div class="trial-controls">
		{#if !disposeTab}
			{#await import('./GitCatalogLauncher.svelte') then { default: GitCatalogLauncher }}
				<GitCatalogLauncher ready={showGitCatalog} />
			{:catch}
				<span role="alert">Could not load the Git catalog controls.</span>
			{/await}
		{:else if !active}
			<button type="button" onclick={() => showTrial()}>Show Git Catalog</button>
		{/if}
		<span
			>{gitCatalogEdit
				? 'Generated Git samples only. Opens read-only.'
				: 'Generated Git samples only. Read-only.'}</span
		>
	</div>
{:else if gitSample}
	<div class="trial-controls">
		{#if !disposeTab}
			{#await import('./GitInspectionLauncher.svelte') then { default: GitInspectionLauncher }}
				<GitInspectionLauncher ready={showGitSample} editable={gitEdit} />
			{:catch}
				<span role="alert">Could not load the Git sample controls.</span>
			{/await}
		{:else if !active}
			<button type="button" onclick={() => showTrial()}>Show Git Sample</button>
		{/if}
		<span
			>{gitEdit
				? 'Clean generated Git samples only. One sample per launch.'
				: 'Generated Git samples only. Read-only.'}</span
		>
	</div>
{:else if manual}
	<div class="trial-controls">
		{#if !disposeTab}
			{#await import('./ManualProjectLauncher.svelte') then { default: ManualProjectLauncher }}
				<ManualProjectLauncher ready={showSample} />
			{:catch}
				<span role="alert">Could not load the sample project controls.</span>
			{/await}
		{:else if !active}
			<button type="button" onclick={() => showSample()}>Show Sample Project</button>
		{/if}
		<span>Sample projects only. One project per launch.</span>
	</div>
{:else if !desktop}
	<div class="trial-controls">
		{#if !active}
			<button type="button" bind:this={launcher} onclick={() => showSample()}>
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
