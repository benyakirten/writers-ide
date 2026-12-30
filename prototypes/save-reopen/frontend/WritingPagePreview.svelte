<script lang="ts">
	import { onDestroy } from 'svelte';
	import type { Node } from 'prosemirror-model';
	import { EditorState } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import { PageLayoutManager } from '$lib/editor/state/pagination/page-layout.svelte';
	import { decodeAuthoredContent } from '../../../e2e/fixtures/word-processing/authored-content-probe';
	import { encodeMarkedContent } from '../../../e2e/fixtures/word-processing/layout-marker-model';
	import { writingPreviewNodeViews } from './writing-preview-image';

	type Props = { doc: Node };
	const { doc }: Props = $props();
	const layout = new PageLayoutManager();
	const pageLimit = 32;
	let host: HTMLElement;
	let view: EditorView | undefined;
	let width = $state<280 | 520>(520);
	let error = $state('');

	function rebuild(target: HTMLElement, source: Node, width: number): void {
		error = '';
		try {
			const authored = encodeMarkedContent(source);
			const pageTree = decodeAuthoredContent(authored);
			const state = EditorState.create({ doc: pageTree });
			if (view) {
				view.updateState(state);
			} else {
				view = new EditorView(target, {
					state,
					editable: () => false,
					nodeViews: writingPreviewNodeViews,
				});
			}
			for (const next of layout.paginateRange('writing-preview', view, 0, pageLimit)) {
				if (next >= pageLimit) {
					throw new Error(`Preview at ${width}px reached the fixture page limit.`);
				}
			}
		} catch (cause) {
			view?.destroy();
			view = undefined;
			error = `Could not build page preview: ${String(cause)}`;
		}
	}

	$effect(() => {
		rebuild(host, doc, width);
	});
	onDestroy(() => view?.destroy());
</script>

<section id="writing-page-preview" aria-label="Writing page preview">
	<h2>Read-only page preview</h2>
	<button id="writing-preview-narrow" onclick={() => (width = 280)}>Narrow page preview</button>
	<button id="writing-preview-wide" onclick={() => (width = 520)}>Wide page preview</button>
	{#if error}<p role="alert">{error}</p>{/if}
	<div class="preview" data-width={width} bind:this={host}></div>
</section>

<style>
	.preview :global(.ProseMirror) {
		font: 16px / 20px monospace;
		padding: 0;
		border: 0;
		white-space: pre-wrap;
	}
	.preview :global(.prosemirror-page) {
		box-sizing: border-box;
		width: 520px;
		height: 256px;
		padding: 12px;
		border: 1px solid;
		margin-bottom: 12px;
	}
	.preview[data-width='280'] :global(.prosemirror-page) {
		width: 280px;
	}
	.preview :global(.prosemirror-page > p),
	.preview :global(.prosemirror-page > h2),
	.preview :global(.prosemirror-page blockquote),
	.preview :global(.prosemirror-page blockquote p) {
		margin: 0;
	}
</style>
