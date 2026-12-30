<script lang="ts">
	import { DOMSerializer, type Node } from 'prosemirror-model';
	import { onMount } from 'svelte';
	import type { HistoryPreview } from '../project';

	const {
		commit,
		preview,
		doc,
		pending,
		error,
		onChapter,
		onClose,
	}: {
		commit: string;
		preview?: HistoryPreview;
		doc?: Node;
		pending: boolean;
		error: string;
		onChapter: (id: string) => void;
		onClose: () => void;
	} = $props();
	let dialog: HTMLDialogElement;
	let body = $state<HTMLElement>();

	onMount(() => dialog.showModal());
	$effect(() => {
		if (body && doc) {
			const serializer = DOMSerializer.fromSchema(doc.type.schema);
			body.replaceChildren(serializer.serializeFragment(doc.content));
		}
	});
</script>

<dialog bind:this={dialog} aria-label="Revision preview" onclose={onClose}>
	<header>
		<h2>Preview revision <code>{commit.slice(0, 8)}</code></h2>
		<form method="dialog"><button type="submit">Close Preview</button></form>
	</header>
	<p>Read-only. Previewing does not switch revisions or update project files.</p>
	{#if preview?.revision.chapters.length}
		<label>
			Chapter in this revision
			<select value={preview.chapter} onchange={(event) => onChapter(event.currentTarget.value)}>
				{#each preview.revision.chapters as chapter (chapter.id)}
					<option value={chapter.id}>{chapter.title}</option>
				{/each}
			</select>
		</label>
	{/if}
	{#if pending}
		<p role="status">Loading revision preview…</p>
	{:else if error}
		<p role="alert">{error}</p>
	{:else if doc}
		<!-- svelte-ignore a11y_no_noninteractive_tabindex (The scrollable chapter needs keyboard focus.) -->
		<section aria-label="Read-only chapter" tabindex="0" bind:this={body}></section>
	{:else}
		<p>There are no chapters in this revision.</p>
	{/if}
</dialog>

<style>
	dialog {
		width: min(70vw, 58rem);
		height: 78vh;
		max-width: calc(100vw - 2rem);
		padding: 1.5rem;
		border: 1px solid hsl(var(--border));
		border-radius: 0.5rem;
		background: hsl(var(--background));
		color: hsl(var(--foreground));
	}
	dialog[open] {
		display: flex;
		flex-direction: column;
		gap: 0.75rem;
	}
	dialog::backdrop {
		background: rgb(0 0 0 / 45%);
	}
	header {
		display: flex;
		justify-content: space-between;
		gap: 1rem;
	}
	button,
	select {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem;
	}
	section {
		flex: 1;
		min-height: 0;
		overflow: auto;
		overflow-wrap: anywhere;
		padding: 0.75rem;
	}
	section :global(p) {
		margin-block: 0 0.75rem;
	}
	section :global(h2),
	section :global(h3) {
		font-weight: bold;
		margin-block: 0.75rem;
	}
	@media (max-width: 600px) {
		dialog {
			width: calc(100vw - 2rem);
		}
	}
</style>
