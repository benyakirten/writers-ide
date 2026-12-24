<script lang="ts">
	import { redoDepth, undoDepth } from 'prosemirror-history';
	import { EditorView } from 'prosemirror-view';
	import { onMount } from 'svelte';
	import 'prosemirror-view/style/prosemirror.css';
	import { createBoundaryFixture, inspectChapters } from './manuscript-boundary';

	let host: HTMLDivElement;
	let report = $state('');
	let selection = $state('');

	onMount(() => {
		const view = new EditorView(host, {
			state: createBoundaryFixture(),
			attributes: { 'aria-label': 'Manuscript', role: 'textbox', 'aria-multiline': 'true' },
			dispatchTransaction(this: EditorView, transaction) {
				this.updateState(this.state.apply(transaction));
				publish(this);
			},
		});
		publish(view);
		return () => view.destroy();
	});

	function publish(view: EditorView): void {
		const { state } = view;
		const { $anchor: anchor, $head: head } = state.selection;
		selection = JSON.stringify({
			anchor: [anchor.index(0), anchor.parentOffset],
			head: [head.index(0), head.parentOffset],
		});
		report = JSON.stringify({
			chapters: inspectChapters(state.doc),
			undo: undoDepth(state),
			redo: redoDepth(state),
		});
	}
</script>

<h1>Manuscript boundary fixture</h1>
<div class="manuscript" bind:this={host}></div>
<output data-testid="manuscript-report" data-selection={selection}>{report}</output>

<style>
	.manuscript {
		max-width: 35rem;
		padding: 1rem;
	}

	.manuscript :global([data-chapter-boundary]) {
		border-block-start: 1px dashed currentColor;
		margin-block: 0.5rem;
	}
</style>
