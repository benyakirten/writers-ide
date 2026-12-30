<script lang="ts">
	import { onMount } from 'svelte';
	import type { Node } from 'prosemirror-model';
	import { EditorView } from 'prosemirror-view';
	import { PAGINATION_TRANSACTION_META_KEY } from '../prosemirror/view/constants';
	import { PageLayoutManager } from '../state/pagination/page-layout.svelte';
	import { createPreviewState } from './draft';

	const { id, doc }: { id: string; doc: Node } = $props();
	const stepLimit = 8;
	const sizeLimit = 2000;
	let host: HTMLDivElement;
	let message = $state('');

	onMount(() => {
		if (doc.content.size > sizeLimit) {
			message = 'The chapter is too long for this sample preview. You can still edit it.';
			return;
		}
		const layout = new PageLayoutManager();
		let view: EditorView | undefined;
		try {
			view = new EditorView(host, {
				state: createPreviewState(doc),
				editable: () => false,
				attributes: { tabindex: '0' },
				dispatchTransaction(this: EditorView, transaction) {
					if (transaction.getMeta(PAGINATION_TRANSACTION_META_KEY)) {
						this.updateState(this.state.apply(transaction));
					}
				},
			});
			const pages = layout.paginateRange(id, view, 0);
			let steps = 0;
			for (const _page of pages) {
				steps++;
				if (steps >= stepLimit) {
					view.destroy();
					message = 'The chapter is too long for this sample preview. You can still edit it.';
					return;
				}
			}
		} catch (error) {
			view?.destroy();
			message = 'Could not build the sample page preview.';
			console.error('Sample page preview unavailable', error);
			return;
		}
		return () => view.destroy();
	});
</script>

<section aria-label="Page preview">
	<h3>Page preview</h3>
	{#if message}<p role="status">{message}</p>{/if}
	<div class="preview" bind:this={host}></div>
</section>

<style>
	.preview {
		--editor-width: 280px;
		--editor-height: 180px;
		--editor-x-padding: 12px;
		--editor-y-padding: 12px;
	}

	.preview :global(.prosemirror-page) {
		box-sizing: border-box;
		border: 1px solid currentColor;
		margin-block: 0.5rem;
	}
</style>
