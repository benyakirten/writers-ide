<script lang="ts">
	import type { Node } from 'prosemirror-model';
	import type { TabComponentProps } from '../state/tab-state-registry.svelte';
	import { readGitCatalogChapter, type GitCatalogTabData } from './git-catalog';
	import ReadOnlySampleChapter from './ReadOnlySampleChapter.svelte';
	import type { ChapterId } from './sample';

	const { id, tabs, data }: TabComponentProps = $props();
	const catalog = $derived((data as GitCatalogTabData | undefined)?.catalog);
	const titles = { 'chapter-five': 'Chapter Five', 'chapter-six': 'Chapter Six' };
	type LoadedChapter = { chapter: ChapterId; doc: Node; readMs: number; responseMs: number };
	let loaded = $state.raw<LoadedChapter>();
	let loading = $state<ChapterId>();
	let failure = $state('');

	async function selectChapter(chapter: ChapterId): Promise<void> {
		if (loading) {
			return;
		}
		loading = chapter;
		loaded = undefined;
		failure = '';
		const start = performance.now();
		try {
			const { doc, readMs } = await readGitCatalogChapter(chapter);
			const responseMs = performance.now() - start;
			loaded = { chapter, doc, readMs, responseMs };
		} catch (error) {
			const message = error instanceof Error ? error.message : String(error);
			failure = `Could not load ${titles[chapter]}: ${message}`;
		} finally {
			loading = undefined;
		}
	}
</script>

{#if catalog}
	<section class="catalog" aria-label="Read-only Git catalog">
		<h2>Read-only Git catalog</h2>
		<p>Saved commit <code>{catalog.commit}</code>. Visible files have not been checked.</p>
		<p>Catalog read: {catalog.readMs.toFixed(2)} ms in Rust.</p>
		<ol aria-label="Chapter order">
			{#each catalog.order as chapter (chapter)}
				<li>
					<button
						type="button"
						aria-disabled={loading !== undefined}
						aria-pressed={loaded?.chapter === chapter}
						onclick={() => selectChapter(chapter)}>{titles[chapter]}</button
					>
				</li>
			{/each}
		</ol>
		{#if loading}
			<p role="status">Loading {titles[loading]}…</p>
		{:else if failure}
			<p role="alert">{failure}</p>
		{:else if loaded}
			<p>
				Chapter read: {loaded.readMs.toFixed(2)} ms in Rust. Response and decode: {loaded.responseMs.toFixed(
					2,
				)} ms.
			</p>
			{#key loaded}
				<ReadOnlySampleChapter
					doc={loaded.doc}
					label={`Saved ${titles[loaded.chapter]}`}
					activate={() => tabs.activate(id)}
				/>
			{/key}
		{:else}
			<p>Select a chapter to load its saved text.</p>
		{/if}
	</section>
{/if}

<style>
	.catalog {
		display: grid;
		gap: 0.5rem;
		padding: 1rem;
	}

	ol {
		list-style: decimal;
		padding-inline-start: 1.5rem;
	}

	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}

	button[aria-disabled='true'] {
		opacity: 0.6;
	}

	code {
		overflow-wrap: anywhere;
	}
</style>
