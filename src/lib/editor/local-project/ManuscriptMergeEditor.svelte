<script lang="ts">
	import { onMount } from 'svelte';
	import type { Node } from 'prosemirror-model';
	import { DecorationSet, EditorView } from 'prosemirror-view';
	import { measureStackedParagraph } from './manuscript-page-gap';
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
	let narrow = $state(true);

	onMount(() => {
		const { state, snapshot } = createManuscriptEditor(initialChapters, initialBodies);
		let compositionFrame = 0;
		let layoutFrame = 0;
		let layout = DecorationSet.empty;
		let composing = false;

		function scheduleLayout(): void {
			if (layoutFrame || composing) {
				return;
			}
			layoutFrame = requestAnimationFrame(() => {
				layoutFrame = 0;
				if (composing || view.composing) {
					return;
				}
				layout = measureStackedParagraph(view);
				view.setProps({ decorations: () => layout });
			});
		}
		function waitForComposition(target: EditorView): void {
			if (target.composing) {
				compositionFrame = requestAnimationFrame(() => waitForComposition(target));
				return;
			}
			composing = false;
			onComposition(false);
			scheduleLayout();
		}

		const view = new EditorView(host, {
			state,
			attributes: { role: 'textbox', 'aria-label': 'Manuscript text', 'aria-multiline': 'true' },
			transformCopied: copyAuthoredSlice,
			decorations: () => layout,
			handleDOMEvents: {
				compositionstart() {
					cancelAnimationFrame(compositionFrame);
					composing = true;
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
				const changed = next.doc !== previous;
				if (changed) {
					layout = layout.map(transaction.mapping, next.doc);
				}
				this.updateState(next);
				if (changed) {
					scheduleLayout();
					const { chapters, bodies } = snapshot(next.doc);
					onEdit(chapters, bodies);
				}
			},
		});
		let width = 0;
		const observer = new ResizeObserver(([entry]) => {
			if (entry.contentRect.width !== width) {
				width = entry.contentRect.width;
				scheduleLayout();
			}
		});
		observer.observe(view.dom);
		scheduleLayout();
		return () => {
			observer.disconnect();
			cancelAnimationFrame(layoutFrame);
			cancelAnimationFrame(compositionFrame);
			view.destroy();
		};
	});
</script>

<button
	type="button"
	onmousedown={(event) => event.preventDefault()}
	onclick={() => (narrow = !narrow)}
>
	{narrow ? 'Use wide pages' : 'Use narrow pages'}
</button>
<div class="draft" class:narrow bind:this={host}></div>

<style>
	.draft {
		max-width: 42rem;
		margin-inline: auto;
	}

	.draft.narrow {
		max-width: 26rem;
	}

	.draft :global(.ProseMirror) {
		min-height: 16rem;
		padding: 1rem;
		border: 1px solid hsl(var(--border));
		line-height: 1.6;
		overflow-wrap: anywhere;
	}

	.draft :global([data-stacked-page-gap]) {
		display: block;
		height: 40px;
		border-block: 1px solid hsl(var(--border));
		background: hsl(var(--background));
		pointer-events: none;
		user-select: none;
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
