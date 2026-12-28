<script lang="ts">
	import { onMount } from 'svelte';
	import type { Node } from 'prosemirror-model';
	import { Plugin, PluginKey, type Transaction } from 'prosemirror-state';
	import type { AttrStep } from 'prosemirror-transform';
	import type { EditorView } from 'prosemirror-view';
	import 'prosemirror-view/style/prosemirror.css';
	import { createView } from '../prosemirror/view/editor';
	import { PAGINATION_TRANSACTION_META_KEY } from '../prosemirror/view/constants';
	import Editors from '../prosemirror/prose-mirror-editor.svelte';
	import { PageLayoutManager, PageLayoutMetaTransactionType } from '../state/page-layout.svelte';
	import { PageObserver } from '../state/page-observer.svelte';
	import { workQueue } from '../state/work-queue.svelte';
	import {
		appendPagedChapter,
		chapterPaginationProvenance,
		copyPagedSelection,
		paginateChapterFrom,
		readPagedChapter,
		readPagedChapterWindow,
		repairConsumedContinuation,
		type PagedChapterWindow,
	} from './paged-chapter-model';

	type Neighbor = {
		id: string;
		read: () => Promise<Node | null>;
		canAdmit: () => boolean;
		onLoaded: (doc: Node) => void;
		onEdit: (doc: Node) => void;
	};

	const {
		doc,
		title,
		onEdit,
		onComposition,
		neighbor,
	}: {
		doc: Node;
		title: string;
		onEdit: (doc: Node) => void;
		onComposition: (active: boolean) => void;
		neighbor?: Neighbor;
	} = $props();
	let host: HTMLDivElement;
	let viewport: HTMLDivElement;
	let issue = $state('');
	let neighborStatus = $state<'idle' | 'loading' | 'ready' | 'failed'>('idle');
	let retryNeighbor: (() => void) | undefined;

	onMount(() => {
		const id = `project-paged-chapter:${crypto.randomUUID()}`;
		const layout = new PageLayoutManager(chapterPaginationProvenance());
		const neighborTarget = neighbor;
		const admissionKey = new PluginKey('paged-chapter-admission');
		let verified = doc;
		let nextVerified: Node | undefined;
		let waiting: Node | undefined;
		let neighborFrame = 0;
		let alive = true;
		const projections = new WeakMap<Node, PagedChapterWindow>();
		const historyRepairs = new WeakMap<
			Transaction,
			{ step: AttrStep; projection: PagedChapterWindow }
		>();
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
			admitNeighbor();
		}

		function stopLayout(): void {
			const entry = Editors.get(id);
			if (entry) {
				PageObserver.deregister(entry.viewId);
				workQueue.cancelView(entry.viewId);
			}
			layoutStopped = true;
		}

		function admitNeighbor(): void {
			if (!waiting || !neighborTarget || !alive) {
				return;
			}
			if (!neighborTarget.canAdmit()) {
				waiting = undefined;
				neighborStatus = 'failed';
				return;
			}
			const entry = Editors.get(id);
			if (!entry || composing || entry.view.composing) {
				return;
			}
			const { view } = entry;
			const body = waiting;
			waiting = undefined;
			const transaction = appendPagedChapter(view.state.tr, neighborTarget.id, body);
			view.dispatch(transaction.setMeta(admissionKey, body));
			const admitted = projections.get(view.state.doc)?.next;
			if (!admitted) {
				neighborStatus = 'failed';
				return;
			}
			nextVerified = admitted;
			neighborTarget.onLoaded(admitted);
			neighborStatus = 'ready';
		}

		async function loadNeighbor(): Promise<void> {
			if (
				!neighborTarget ||
				!alive ||
				!neighborTarget.canAdmit() ||
				nextVerified ||
				neighborStatus === 'loading'
			) {
				return;
			}
			neighborStatus = 'loading';
			try {
				const body = await neighborTarget.read();
				if (!alive) {
					return;
				}
				if (!body || !neighborTarget.canAdmit()) {
					neighborStatus = 'failed';
					return;
				}
				waiting = body;
				admitNeighbor();
			} catch {
				if (alive) {
					neighborStatus = 'failed';
				}
			}
		}

		function checkNeighbor(): void {
			if (!neighborTarget || !alive || neighborStatus !== 'idle' || neighborFrame) {
				return;
			}
			neighborFrame = requestAnimationFrame(() => {
				neighborFrame = 0;
				const end = Editors.get(id)?.view.dom.lastElementChild?.lastElementChild;
				if (!end) {
					return;
				}
				const edge = end.getBoundingClientRect().bottom;
				const bounds = viewport.getBoundingClientRect();
				if (edge >= bounds.top && edge <= bounds.bottom) {
					void loadNeighbor();
				}
			});
		}

		function copyAcrossPages(view: EditorView, event: ClipboardEvent): boolean {
			const clipboard = event.clipboardData;
			if (!clipboard || view.composing) {
				return false;
			}
			const slice = copyPagedSelection(view.state.selection);
			if (!slice) {
				return false;
			}
			const { dom, text } = view.serializeForClipboard(slice);
			clipboard.clearData();
			clipboard.setData('text/html', dom.innerHTML);
			clipboard.setData('text/plain', text);
			event.preventDefault();
			return true;
		}

		const verification = new Plugin({
			props: {
				attributes: { role: 'textbox', 'aria-label': 'Paged chapter', 'aria-multiline': 'true' },
				handleDOMEvents: {
					copy: copyAcrossPages,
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
			appendTransaction(transactions, _before, after) {
				const [root] = transactions;
				const repair = root && historyRepairs.get(root);
				if (!repair || after.doc !== root.doc) {
					return;
				}
				// An appended step is part of the history reversal, so Redo also reverses the repair.
				const fix = after.tr.step(repair.step).setStoredMarks(after.storedMarks);
				projections.set(fix.doc, repair.projection);
				if (!layoutStopped) {
					issue = '';
				}
				return fix;
			},
			filterTransaction(transaction, state) {
				if (!transaction.docChanged) {
					return true;
				}
				const meta = transaction.getMeta(PAGINATION_TRANSACTION_META_KEY);
				const automatic = meta && meta.type !== PageLayoutMetaTransactionType.BreakPeering;
				const admission = transaction.getMeta(admissionKey) as Node | undefined;
				const nextId = nextVerified && neighborTarget?.id;
				try {
					const expectedNext = admission ? neighborTarget?.id : nextId;
					const authored = readPagedChapterWindow(transaction.doc, expectedNext);
					if (automatic || admission) {
						const before = projections.get(state.doc) ?? readPagedChapterWindow(state.doc, nextId);
						const expectedBody = admission ?? before.next;
						const nextMatches = authored.next
							? !!expectedBody && authored.next.eq(expectedBody)
							: !expectedBody;
						if (!authored.first.eq(before.first) || !nextMatches) {
							throw new Error('Layout or admission changed the authored manuscript.');
						}
					}
					projections.set(transaction.doc, authored);
					if (!layoutStopped) {
						issue = '';
					}
					return true;
				} catch {
					const step = repairConsumedContinuation(transaction);
					const candidate = step?.apply(transaction.doc).doc;
					if (step && candidate) {
						try {
							const projection = readPagedChapterWindow(candidate, nextId);
							historyRepairs.set(transaction, { step, projection });
							return true;
						} catch {
							// The narrow repair did not produce a valid authored draft.
						}
					}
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
						if (authored && !authored.first.eq(verified)) {
							verified = authored.first;
							onEdit(authored.first);
						}
						if (
							neighborTarget &&
							authored?.next &&
							nextVerified &&
							!authored.next.eq(nextVerified)
						) {
							nextVerified = authored.next;
							neighborTarget.onEdit(authored.next);
						}
						checkNeighbor();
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
		const resize = neighborTarget ? new ResizeObserver(checkNeighbor) : undefined;
		resize?.observe(viewport);
		viewport.addEventListener('scroll', checkNeighbor, { passive: true });
		retryNeighbor = () => void loadNeighbor();
		checkNeighbor();
		return () => {
			alive = false;
			cancelAnimationFrame(neighborFrame);
			resize?.disconnect();
			viewport.removeEventListener('scroll', checkNeighbor);
			cancelAnimationFrame(compositionFrame);
			if (composing) {
				onComposition(false);
			}
			dispose?.();
		};
	});
</script>

<p class="trial-label">
	Development trial · Fixed-size pages · {neighbor
		? 'One adjacent chapter'
		: 'One chapter at a time'}
</p>
{#if neighbor}
	<div class="neighbor-feedback" aria-live="polite">
		{#if neighborStatus === 'loading'}
			Loading the next chapter…
		{:else if neighborStatus === 'failed'}
			<button type="button" onclick={() => retryNeighbor?.()}>Retry next chapter</button>
		{/if}
	</div>
{/if}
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
	.neighbor-feedback {
		min-block-size: 1.5rem;
		padding-inline: 0.75rem;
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
