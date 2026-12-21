<script lang="ts">
	import type { TabComponentProps } from '../state/tab-state-registry.svelte';
	import SamplePagePreview from './SamplePagePreview.svelte';
	import { sampleProject } from './sample';

	const { id, tabs }: TabComponentProps = $props();
</script>

<section class="sample" aria-label="Sample project">
	<h2>Sample project</h2>
	<nav aria-label="Project outline">
		<ul>
			<li>
				<span>{sampleProject.series}</span>
				<ul>
					<li>
						<span>{sampleProject.book}</span>
						<ul>
							<li aria-current="true">{sampleProject.chapter}</li>
						</ul>
					</li>
				</ul>
			</li>
		</ul>
	</nav>
	<section aria-label="Authored chapter">
		<h3>Authored chapter</h3>
		{#each sampleProject.blocks as block}
			{#if block.kind === 'heading'}
				<h4>{block.text}</h4>
			{:else if block.kind === 'paragraph'}
				<p>{block.text}</p>
			{:else}
				<hr aria-label="Explicit page break" />
			{/if}
		{/each}
	</section>
	{#if tabs.active === id}
		<SamplePagePreview {id} />
	{/if}
</section>

<style>
	.sample {
		box-sizing: border-box;
		height: 100%;
		overflow: auto;
		padding: 1rem;
		border-inline-start: 1px solid hsl(var(--border));
	}

	.sample > :not(:first-child) {
		margin-block-start: 1rem;
	}

	ul {
		list-style: disc;
		padding-inline-start: 1.5rem;
	}

	[aria-current='true'] {
		font-weight: bold;
	}

	hr {
		margin-block: 0.5rem;
	}
</style>
