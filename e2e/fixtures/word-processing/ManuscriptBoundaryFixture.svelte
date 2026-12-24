<script lang="ts">
	import { redoDepth, undoDepth } from 'prosemirror-history';
	import { EditorView } from 'prosemirror-view';
	import { onMount } from 'svelte';
	import 'prosemirror-view/style/prosemirror.css';
	import { createBoundaryFixture, inspectChapters } from './manuscript-boundary';

	let host: HTMLDivElement;
	let report = $state('');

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
		report = JSON.stringify({
			chapters: inspectChapters(state.doc),
			undo: undoDepth(state),
			redo: redoDepth(state),
		});
	}
</script>

<h1>Manuscript boundary fixture</h1>
<div class="manuscript" bind:this={host}></div>
<output data-testid="manuscript-report">{report}</output>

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
