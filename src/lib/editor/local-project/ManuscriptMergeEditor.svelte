<script lang="ts">
	import { onMount } from 'svelte';
	import type { Node } from 'prosemirror-model';
	import { EditorView } from 'prosemirror-view';
	import {
		applyManuscriptTransaction,
		copyAuthoredSlice,
		createManuscriptEditor,
	} from './manuscript-merge';
	import type { Chapter } from './project';

	const {
		initialChapters,
		initialBodies,
		onEdit,
		onComposition,
	}: {
		initialChapters: readonly Chapter[];
		initialBodies: ReadonlyMap<string, Node>;
		onEdit: (chapters: readonly Chapter[], bodies: ReadonlyMap<string, Node>) => void;
		onComposition: (active: boolean) => void;
	} = $props();

	let host: HTMLDivElement;

	onMount(() => {
		const { state, snapshot } = createManuscriptEditor(initialChapters, initialBodies);
		let compositionFrame = 0;
		function waitForComposition(target: EditorView): void {
			if (target.composing) {
				compositionFrame = requestAnimationFrame(() => waitForComposition(target));
				return;
			}
			onComposition(false);
		}

		const view = new EditorView(host, {
			state,
			attributes: { role: 'textbox', 'aria-label': 'Manuscript text', 'aria-multiline': 'true' },
			transformCopied: copyAuthoredSlice,
			handleDOMEvents: {
				compositionstart() {
					cancelAnimationFrame(compositionFrame);
					onComposition(true);
					return false;
				},
				compositionend(target) {
					compositionFrame = requestAnimationFrame(() => waitForComposition(target));
					return false;
				},
			},
			dispatchTransaction(this: EditorView, transaction) {
				const previous = this.state.doc;
				const next = applyManuscriptTransaction(this.state, transaction);
				this.updateState(next);
				if (next.doc !== previous) {
					const { chapters, bodies } = snapshot(next.doc);
					onEdit(chapters, bodies);
				}
			},
		});
		return () => {
			cancelAnimationFrame(compositionFrame);
			view.destroy();
		};
	});
</script>

<div class="draft" bind:this={host}></div>

<style>
	.draft :global(.ProseMirror) {
		min-height: 16rem;
		padding: 1rem;
		border: 1px solid hsl(var(--border));
		line-height: 1.6;
		overflow-wrap: anywhere;
	}

	.draft :global(h2) {
		font-size: 1.35em;
		font-weight: bold;
	}

	.draft :global([data-chapter-boundary]) {
		margin-block: 1rem;
		border-block-start: 1px solid currentColor;
	}

	.draft :global([data-authored-page-break]) {
		margin-block: 0.75rem;
		border-block-start: 1px dashed currentColor;
	}
</style>
