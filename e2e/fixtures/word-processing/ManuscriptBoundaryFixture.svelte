<script lang="ts">
	import { redoDepth, undoDepth } from 'prosemirror-history';
	import { EditorView } from 'prosemirror-view';
	import { onMount } from 'svelte';
	import 'prosemirror-view/style/prosemirror.css';
	import {
		createBoundaryFixture,
		createSpanningParagraphFixture,
		inspectChapters,
	} from './manuscript-boundary';
	import { measureManuscriptPages } from './manuscript-page-layout';
	import { measureStackedParagraph } from '../../../src/lib/editor/local-project/manuscript-page-gap';

	const {
		paginated = false,
		fragmented = false,
		stacked = false,
	}: {
		paginated?: boolean;
		fragmented?: boolean;
		stacked?: false | 'paragraph' | 'manuscript';
	} = $props();

	let host: HTMLDivElement;
	let report = $state('');
	let selection = $state('');
	let narrow = $state(true);

	onMount(() => {
		let frame = 0;
		const view = new EditorView(host, {
			state:
				fragmented || stacked
					? createSpanningParagraphFixture(stacked === 'manuscript')
					: createBoundaryFixture(),
			attributes: { 'aria-label': 'Manuscript', role: 'textbox', 'aria-multiline': 'true' },
			dispatchTransaction(this: EditorView, transaction) {
				this.updateState(this.state.apply(transaction));
				publish(this);
				if (transaction.docChanged) {
					scheduleLayout();
				}
			},
		});
		function scheduleLayout(): void {
			if ((!paginated && !stacked) || frame !== 0) {
				return;
			}
			frame = requestAnimationFrame(() => {
				frame = 0;
				const { doc } = view.state;
				const decorations = stacked ? measureStackedParagraph(view) : measureManuscriptPages(view);
				view.setProps({ decorations: (state) => (state.doc === doc ? decorations : null) });
			});
		}

		let width = 0;
		const observer =
			paginated || stacked
				? new ResizeObserver(([entry]) => {
						if (entry.contentRect.width !== width) {
							width = entry.contentRect.width;
							scheduleLayout();
						}
					})
				: undefined;
		observer?.observe(host);
		scheduleLayout();
		publish(view);
		return () => {
			observer?.disconnect();
			cancelAnimationFrame(frame);
			view.destroy();
		};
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
{#if paginated || fragmented || stacked}
	<button
		type="button"
		onmousedown={(event) => event.preventDefault()}
		onclick={() => (narrow = !narrow)}
	>
		{narrow ? 'Use wide pages' : 'Use narrow pages'}
	</button>
{/if}
<div
	class="manuscript"
	class:paginated
	class:fragmented
	class:stacked={!!stacked}
	class:narrow
	bind:this={host}
></div>
<output data-testid="manuscript-report" data-selection={selection}>{report}</output>

<style>
	.manuscript {
		max-width: 35rem;
		padding: 1rem;
	}

	.fragmented,
	.stacked {
		width: 365px;
	}

	.fragmented.narrow,
	.stacked.narrow {
		width: 228px;
	}

	.stacked :global(.ProseMirror) {
		font: 16px / 20px monospace;
	}

	.stacked :global(.ProseMirror > p) {
		margin: 0;
	}

	.stacked :global([data-stacked-page-gap]) {
		display: block;
		box-sizing: border-box;
		height: 40px;
		border-block: 1px solid #a9a9a9;
		background: #efefef;
		pointer-events: none;
		user-select: none;
	}

	.fragmented :global(.ProseMirror) {
		height: 100px;
		column-count: 1;
		column-fill: auto;
		column-gap: 40px;
		column-rule: 1px solid #a9a9a9;
		font: 16px / 20px monospace;
	}

	.fragmented :global(.ProseMirror > p) {
		margin: 0;
		orphans: 1;
		widows: 1;
	}

	.paginated {
		width: 350px;
	}

	.paginated.narrow {
		width: 158px;
	}

	.paginated :global(.ProseMirror > *) {
		position: relative;
		margin: 0;
	}

	.paginated :global(.ProseMirror > p) {
		padding-block: 4px;
		font: 16px / 20px monospace;
	}

	.paginated :global(.ProseMirror > [data-page-start]) {
		margin-block-start: var(--fixture-page-offset);
	}

	.paginated :global(.ProseMirror > [data-page-start]::before) {
		position: absolute;
		inset: -25px 0 auto;
		border-block: 1px solid #a9a9a9;
		height: 12px;
		background: #efefef;
		content: '';
		pointer-events: none;
	}

	.manuscript :global([data-chapter-boundary]) {
		border-block-start: 1px dashed currentColor;
	}

	.manuscript:not(.paginated) :global([data-chapter-boundary]) {
		margin-block: 0.5rem;
	}
</style>
