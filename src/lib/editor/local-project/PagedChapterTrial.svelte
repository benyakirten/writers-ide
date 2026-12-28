<script lang="ts">
	import { onMount } from 'svelte';
	import type { Node } from 'prosemirror-model';
	import { Plugin } from 'prosemirror-state';
	import type { EditorView } from 'prosemirror-view';
	import 'prosemirror-view/style/prosemirror.css';
	import { createView } from '../prosemirror/view/editor';
	import { PAGINATION_TRANSACTION_META_KEY } from '../prosemirror/view/constants';
	import Editors from '../prosemirror/prose-mirror-editor.svelte';
	import { PageLayoutManager, PageLayoutMetaTransactionType } from '../state/page-layout.svelte';
	import { PageObserver } from '../state/page-observer.svelte';
	import { workQueue } from '../state/work-queue.svelte';
	import {
		chapterPaginationProvenance,
		paginateChapterFrom,
		readPagedChapter,
	} from './paged-chapter-model';

	const {
		doc,
		title,
		onEdit,
		onComposition,
	}: {
		doc: Node;
		title: string;
		onEdit: (doc: Node) => void;
		onComposition: (active: boolean) => void;
	} = $props();
	let host: HTMLDivElement;
	let viewport: HTMLDivElement;
	let issue = $state('');

	onMount(() => {
		const id = `project-paged-chapter:${crypto.randomUUID()}`;
		const layout = new PageLayoutManager(chapterPaginationProvenance());
		let verified = doc;
		const projections = new WeakMap<Node, Node>();
		let layoutStopped = false;
		let compositionFrame = 0;
		let composing = false;

		function settleComposition(view: EditorView): void {
			if (view.composing) {
				compositionFrame = requestAnimationFrame(() => settleComposition(view));
				return;
			}
			composing = false;
			onComposition(false);
		}

		function stopLayout(): void {
			const entry = Editors.get(id);
			if (entry) {
				PageObserver.deregister(entry.viewId);
				workQueue.cancelView(entry.viewId);
			}
			layoutStopped = true;
		}

		const verification = new Plugin({
			props: {
				attributes: { role: 'textbox', 'aria-label': 'Paged chapter', 'aria-multiline': 'true' },
				handleDOMEvents: {
					compositionstart() {
						cancelAnimationFrame(compositionFrame);
						composing = true;
						onComposition(true);
						return false;
					},
					compositionend(view) {
						compositionFrame = requestAnimationFrame(() => settleComposition(view));
						return false;
					},
				},
			},
			filterTransaction(transaction, state) {
				if (!transaction.docChanged) {
					return true;
				}
				const meta = transaction.getMeta(PAGINATION_TRANSACTION_META_KEY);
				const automatic = meta && meta.type !== PageLayoutMetaTransactionType.BreakPeering;
				try {
					const authored = readPagedChapter(transaction.doc);
					if (automatic) {
						const before = projections.get(state.doc) ?? readPagedChapter(state.doc);
						if (!authored.eq(before)) {
							throw new Error('Layout changed the chapter.');
						}
					}
					projections.set(transaction.doc, authored);
					if (!layoutStopped) {
						issue = '';
					}
					return true;
				} catch {
					if (automatic) {
						stopLayout();
						issue =
							'Page layout stopped because it could not preserve the chapter. You can save the verified draft.';
					} else {
						issue = 'This edit could not be verified. The chapter was not changed.';
					}
					return false;
				}
			},
			view() {
				return {
					update(view) {
						const authored = projections.get(view.state.doc);
						if (authored && !authored.eq(verified)) {
							verified = authored;
							onEdit(authored);
						}
					},
				};
			},
		});

		let dispose: (() => void) | undefined;
		try {
			const initial = paginateChapterFrom(doc);
			if (!readPagedChapter(initial).eq(doc)) {
				throw new Error('Cannot round-trip the opened chapter.');
			}
			dispose = createView(id, title, initial, host, viewport, { layout, verification });
		} catch {
			issue = 'Could not open this chapter in the paged editor trial.';
		}
		return () => {
			cancelAnimationFrame(compositionFrame);
			if (composing) {
				onComposition(false);
			}
			dispose?.();
		};
	});
</script>

<p class="trial-label">Development trial · Fixed-size pages · One chapter at a time</p>
{#if issue}<p role="alert">{issue}</p>{/if}
<div class="viewport" bind:this={viewport}>
	<div class="host" bind:this={host}></div>
</div>

<style>
	.trial-label {
		margin: 0.25rem 0.75rem 0.5rem;
		color: hsl(var(--muted-foreground));
		font-size: 0.875rem;
	}
	.viewport {
		--paper-gutter: 1.5rem;
		flex: 1;
		min-height: 0;
		min-width: 0;
		overflow: auto;
		background: hsl(var(--muted));
	}
	.host {
		min-inline-size: calc(var(--editor-width) + 2 * var(--paper-gutter));
		padding: var(--paper-gutter);
	}
	.host :global(.prosemirror-page) {
		margin-inline: auto;
		background: hsl(var(--background));
		border-color: hsl(var(--border));
		box-shadow: 0 1px 4px hsl(0 0% 0% / 16%);
	}
	.host :global(.prosemirror-page + .prosemirror-page) {
		margin-block-start: var(--paper-gutter);
	}
	.host :global([contenteditable]) {
		outline: none;
	}
</style>
