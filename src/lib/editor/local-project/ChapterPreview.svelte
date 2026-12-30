<script lang="ts">
	import type { Node } from 'prosemirror-model';
	import { EditorView } from 'prosemirror-view';
	import { PAGINATION_TRANSACTION_META_KEY } from '../prosemirror/view/constants';
	import { PageLayoutManager } from '../state/pagination/page-layout.svelte';
	import { createPreviewState } from './document';

	const { doc, id }: { doc: Node; id: string } = $props();
	let host = $state<HTMLDivElement>();
	let status = $state<'building' | 'ready' | 'error'>('building');

	$effect(() => {
		const target = host;
		const snapshot = doc;
		const layoutId = `local-project-preview:${id}`;
		if (!target) {
			return;
		}

		status = 'building';
		let frame = 0;
		let view: EditorView | undefined;
		const timer = window.setTimeout(() => build(target), 200);

		function fail(): void {
			view?.destroy();
			view = undefined;
			status = 'error';
		}

		function build(element: HTMLDivElement): void {
			try {
				view = new EditorView(element, {
					state: createPreviewState(snapshot),
					editable: () => false,
					attributes: { tabindex: '0', 'aria-label': 'Read-only chapter pages' },
					dispatchTransaction(this: EditorView, transaction) {
						if (transaction.getMeta(PAGINATION_TRANSACTION_META_KEY)) {
							this.updateState(this.state.apply(transaction));
						}
					},
				});
				const layout = new PageLayoutManager();
				const pages = layout.paginateRange(layoutId, view, 0);
				let page = 0;
				let stalled = 0;

				function step(): void {
					try {
						const next = pages.next();
						if (next.done) {
							status = 'ready';
							return;
						}
						stalled = next.value === page ? stalled + 1 : 0;
						page = next.value;
						if (stalled >= 12) {
							fail();
							return;
						}
						frame = requestAnimationFrame(step);
					} catch {
						fail();
					}
				}
				frame = requestAnimationFrame(step);
			} catch {
				fail();
			}
		}

		return () => {
			window.clearTimeout(timer);
			cancelAnimationFrame(frame);
			view?.destroy();
		};
	});
</script>

<section aria-label="Page preview">
	<h3>Page preview (read-only)</h3>
	{#if status === 'building'}
		<p role="status">Laying out pages…</p>
	{:else if status === 'error'}
		<p role="status">Could not lay out this chapter. You can still edit and save it.</p>
	{/if}
	<div class="preview" class:building={status !== 'ready'} bind:this={host}></div>
</section>

<style>
	section {
		min-width: 0;
		margin-block-start: 1rem;
	}

	.preview {
		--editor-width: 440px;
		--editor-height: 560px;
		--editor-x-padding: 32px;
		--editor-y-padding: 32px;
		line-height: 1.6;
		overflow: auto;
		overflow-wrap: anywhere;
	}

	.preview.building {
		height: 0;
		visibility: hidden;
	}

	.preview :global(.prosemirror-page) {
		box-sizing: border-box;
		border: 1px solid hsl(var(--border));
		margin-block: 0.5rem;
	}

	.preview :global(h2) {
		font-size: 1.35em;
		font-weight: bold;
	}
</style>
