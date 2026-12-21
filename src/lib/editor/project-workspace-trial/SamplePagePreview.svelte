<script lang="ts">
	import { onMount } from 'svelte';
	import { EditorState } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import { PAGINATION_TRANSACTION_META_KEY } from '../prosemirror/view/constants';
	import { schema } from '../prosemirror/view/schema';
	import { PageLayoutManager } from '../state/page-layout.svelte';
	import { sampleProject } from './sample';

	const { id }: { id: string } = $props();
	const stepLimit = 8;
	let host: HTMLDivElement;
	let failed = $state(false);

	function createPreviewState(): EditorState {
		const nodes = schema.nodes;
		const blocks = sampleProject.blocks.map((block) => {
			if (block.kind === 'page-break') {
				return nodes.pageEnd.create();
			}
			const text = schema.text(block.text);
			return block.kind === 'heading'
				? nodes.heading.create({ level: 2 }, text)
				: nodes.paragraph.create(null, text);
		});
		const page = nodes.page.create({ index: 0 }, blocks);
		const doc = nodes.doc.create(null, page);
		return EditorState.create({ doc });
	}

	onMount(() => {
		const layout = new PageLayoutManager();
		let view: EditorView | undefined;
		try {
			view = new EditorView(host, {
				state: createPreviewState(),
				editable: () => false,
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
					throw new Error('Sample preview reached its pagination step limit');
				}
			}
		} catch (error) {
			view?.destroy();
			failed = true;
			console.error('Sample page preview unavailable', error);
			return;
		}
		return () => view.destroy();
	});
</script>

<section aria-label="Page preview">
	<h3>Page preview</h3>
	{#if failed}<p role="alert">Could not build the sample page preview.</p>{/if}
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
