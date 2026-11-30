<script lang="ts">
	import { onMount } from 'svelte';
	import { EditorView } from 'prosemirror-view';
	import type { FixtureDocument } from './document';
	let { document, label }: { document: FixtureDocument; label: string } = $props();
	let element: HTMLDivElement;
	onMount(() => {
		const view = new EditorView(element, {
			state: document.state,
			attributes(state) {
				return {
					'aria-label': label,
					role: 'textbox',
					'aria-multiline': 'true',
					'data-selection-text': state.doc.textBetween(state.selection.from, state.selection.to),
					'data-selection-forward': String(state.selection.anchor <= state.selection.head),
				};
			},
			dispatchTransaction(transaction) {
				document.state = view.state.apply(transaction);
				view.updateState(document.state);
			},
		});
		return () => view.destroy();
	});
</script>

<div bind:this={element}></div>

<style>
	:global(.ProseMirror) {
		min-height: 80px;
		padding: 12px;
		border: 1px solid #888;
		white-space: pre-wrap;
	}
</style>
