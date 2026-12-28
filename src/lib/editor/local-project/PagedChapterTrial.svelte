<script lang="ts">
	import { onMount } from 'svelte';
	import type { Node, Slice } from 'prosemirror-model';
	import { Plugin, PluginKey, type Transaction } from 'prosemirror-state';
	import { closeHistory, isHistoryTransaction } from 'prosemirror-history';
	import { Transform, type AttrStep } from 'prosemirror-transform';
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
		crossesPagedChapter,
		hasPagedChapterStart,
		joinAuthoredChapters,
		mergeAtPagedChapterBoundary,
		paginateChapterFrom,
		preparePagedChapterCut,
		preparePagedChapterPaste,
		preparePagedChapterTextReplacement,
		readPagedChapter,
		readPagedChapterWindow,
		verifiesPagedChapterRangeHistory,
		repairConsumedContinuation,
		repairPagedChapterRangeHistory,
		repairPagedParagraphHistory,
		splitPagedContinuation,
		type PagedChapterWindow,
	} from './paged-chapter-model';

	type Neighbor = {
		id: string;
		read: () => Promise<Node | null>;
		canAdmit: () => boolean;
		onLoaded: (doc: Node) => void;
		onChange: (doc: Node | undefined) => void;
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
		const mergeKey = new PluginKey('paged-chapter-merge');
		const rangeEditProjections = new WeakMap<Transaction, Node>();
		const continuationSplits = new WeakSet<Transaction>();
		let verified = doc;
		let nextVerified: Node | undefined;
		let waiting: Node | undefined;
		let neighborFrame = 0;
		let alive = true;
		const projections = new WeakMap<Node, PagedChapterWindow>();
		const historyRepairs = new WeakMap<
			Transaction,
			{ steps: readonly AttrStep[]; projection: PagedChapterWindow }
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

		function mergeBoundary(view: EditorView, event: KeyboardEvent): boolean {
			if (
				!neighborTarget ||
				!nextVerified ||
				!neighborTarget.canAdmit() ||
				composing ||
				view.composing ||
				event.altKey ||
				event.ctrlKey ||
				event.metaKey ||
				event.shiftKey ||
				event.repeat ||
				(event.key !== 'Backspace' && event.key !== 'Delete')
			) {
				return false;
			}
			const direction = event.key === 'Backspace' ? 'backward' : 'forward';
			const merge = mergeAtPagedChapterBoundary(view.state.tr, neighborTarget.id, direction);
			if (!merge) {
				return false;
			}
			view.dispatch(closeHistory(merge).setMeta(mergeKey, true));
			return true;
		}

		function handlePagedKeyDown(view: EditorView, event: KeyboardEvent): boolean {
			if (event.key !== 'Enter') {
				return mergeBoundary(view, event);
			}
			if (
				!view.editable ||
				composing ||
				view.composing ||
				event.isComposing ||
				event.altKey ||
				event.ctrlKey ||
				event.metaKey ||
				event.shiftKey
			) {
				return false;
			}
			const split = splitPagedContinuation(view.state.tr);
			if (!split) {
				return false;
			}
			continuationSplits.add(split);
			view.dispatch(closeHistory(split));
			return true;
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
			writeClipboard(view, clipboard, slice);
			event.preventDefault();
			return true;
		}

		function writeClipboard(view: EditorView, clipboard: DataTransfer, slice: Slice): void {
			const { dom, text } = view.serializeForClipboard(slice);
			clipboard.clearData();
			clipboard.setData('text/html', dom.innerHTML);
			clipboard.setData('text/plain', text);
		}

		function cutAcrossChapters(view: EditorView, event: ClipboardEvent): boolean {
			if (
				!neighborTarget ||
				!nextVerified ||
				!crossesPagedChapter(view.state.selection, neighborTarget.id)
			) {
				return false;
			}
			event.preventDefault();
			const clipboard = event.clipboardData;
			if (
				!clipboard ||
				!view.editable ||
				!neighborTarget.canAdmit() ||
				composing ||
				view.composing
			) {
				return true;
			}
			const before = { first: verified, next: nextVerified };
			let cut: ReturnType<typeof preparePagedChapterCut>;
			try {
				cut = preparePagedChapterCut(view.state.tr, neighborTarget.id, before);
				if (cut) {
					writeClipboard(view, clipboard, cut.slice);
				}
			} catch {
				cut = undefined;
			}
			if (!cut) {
				issue = 'This cut could not be verified. The chapters were not changed.';
				return true;
			}
			rangeEditProjections.set(cut.transaction, cut.expected);
			view.dispatch(closeHistory(cut.transaction).setMeta('uiEvent', 'cut'));
			return true;
		}

		function replaceAcrossChapters(
			view: EditorView,
			input: string | Slice,
			from: number,
			to: number,
			multiline = false,
		): boolean {
			const { selection } = view.state;
			if (!neighborTarget || !nextVerified || !crossesPagedChapter(selection, neighborTarget.id)) {
				return false;
			}
			if (!view.editable || !neighborTarget.canAdmit() || composing || view.composing) {
				return true;
			}
			const before = { first: verified, next: nextVerified };
			let replacement: ReturnType<typeof preparePagedChapterTextReplacement>;
			if (from === selection.from && to === selection.to) {
				try {
					const transaction = view.state.tr;
					replacement =
						typeof input === 'string'
							? preparePagedChapterTextReplacement(
									transaction,
									neighborTarget.id,
									before,
									input,
									multiline,
								)
							: preparePagedChapterPaste(transaction, neighborTarget.id, before, input);
				} catch {
					replacement = undefined;
				}
			}
			if (!replacement) {
				issue = 'This replacement could not be verified. The chapters were not changed.';
				return true;
			}
			rangeEditProjections.set(replacement.transaction, replacement.expected);
			view.dispatch(closeHistory(replacement.transaction));
			return true;
		}

		function pasteAcrossChapters(view: EditorView, event: ClipboardEvent, slice: Slice): boolean {
			const clipboard = event.clipboardData;
			const text = clipboard?.getData('text/plain') ?? '';
			const { from, to } = view.state.selection;
			const input = clipboard?.types.includes('text/html') ? slice : text;
			return replaceAcrossChapters(view, input, from, to, true);
		}

		function keepClipboardLineBreaks(html: string, view: EditorView): string {
			if (
				!nextVerified ||
				!neighborTarget ||
				!crossesPagedChapter(view.state.selection, neighborTarget.id)
			) {
				return html;
			}
			const template = view.dom.ownerDocument.createElement('template');
			template.innerHTML = html;
			const breaks = template.content.querySelectorAll('br');
			if (!breaks.length) {
				return html;
			}
			for (const lineBreak of breaks) {
				const parent = lineBreak.parentElement;
				if (parent?.tagName === 'P' && parent.childNodes.length === 1) {
					lineBreak.remove();
				} else if (parent?.tagName === 'DIV' && parent.childNodes.length === 1) {
					parent.replaceWith(template.ownerDocument.createElement('p'));
				} else {
					// The paged schema has no inline break node. The paste model splits this text into paragraphs.
					lineBreak.replaceWith('\u2028');
				}
			}
			return template.innerHTML;
		}

		function verifyHistoryRepair(
			transaction: Transaction,
			nextId: string | undefined,
			expectedNext: string | undefined,
		): boolean {
			if (!isHistoryTransaction(transaction)) {
				return false;
			}
			const chapterChange = expectedNext !== nextId ? neighborTarget?.id : undefined;
			try {
				let steps: readonly AttrStep[] | undefined;
				if (chapterChange) {
					steps = repairPagedChapterRangeHistory(transaction, expectedNext !== undefined);
				} else if (expectedNext === nextId) {
					const repair = repairConsumedContinuation(transaction);
					steps = repair ? [repair] : undefined;
					if (!steps) {
						const before =
							projections.get(transaction.before) ??
							readPagedChapterWindow(transaction.before, nextId);
						const paragraphRepair = repairPagedParagraphHistory(transaction, before, nextId);
						if (paragraphRepair) {
							historyRepairs.set(transaction, paragraphRepair);
							return true;
						}
					}
				}
				if (!steps?.length) {
					return false;
				}
				const repair = new Transform(transaction.doc);
				for (const step of steps) {
					repair.step(step);
				}
				const projection = readPagedChapterWindow(repair.doc, expectedNext);
				if (chapterChange) {
					const before =
						projections.get(transaction.before) ??
						readPagedChapterWindow(transaction.before, nextId);
					if (
						!verifiesPagedChapterRangeHistory(
							transaction,
							chapterChange,
							before,
							projection,
							repair.doc,
						)
					) {
						return false;
					}
				}
				historyRepairs.set(transaction, { steps, projection });
				return true;
			} catch {
				return false;
			}
		}

		const verification = new Plugin({
			props: {
				attributes: { role: 'textbox', 'aria-label': 'Paged chapter', 'aria-multiline': 'true' },
				handleKeyDown: handlePagedKeyDown,
				handleTextInput: (view, from, to, text) => replaceAcrossChapters(view, text, from, to),
				handlePaste: pasteAcrossChapters,
				transformPastedHTML: keepClipboardLineBreaks,
				handleDOMEvents: {
					copy: copyAcrossPages,
					cut: cutAcrossChapters,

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
				if (
					root &&
					(root.getMeta(mergeKey) || rangeEditProjections.has(root) || continuationSplits.has(root))
				) {
					return closeHistory(after.tr);
				}
				const repair = root && historyRepairs.get(root);
				if (!repair || after.doc !== root.doc) {
					return;
				}
				// An appended step is part of the history reversal, so Redo also reverses the repair.
				const fix = after.tr;
				for (const step of repair.steps) {
					fix.step(step);
				}
				fix.setStoredMarks(after.storedMarks);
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
				const deliberateMerge = transaction.getMeta(mergeKey) === true;
				const rangeEdit = rangeEditProjections.get(transaction);
				const history = isHistoryTransaction(transaction);
				let expectedNext = nextId;
				if (admission) {
					expectedNext = neighborTarget?.id;
				} else if (deliberateMerge || rangeEdit) {
					expectedNext = undefined;
				} else if (history && neighborTarget && neighborStatus === 'ready') {
					expectedNext = hasPagedChapterStart(transaction.doc, neighborTarget.id)
						? neighborTarget.id
						: undefined;
				}
				try {
					const authored = readPagedChapterWindow(transaction.doc, expectedNext);
					if (rangeEdit && !authored.first.eq(rangeEdit)) {
						throw new Error('Chapter edit changed content outside the verified range.');
					}
					if (deliberateMerge || (history && expectedNext !== nextId)) {
						const before = projections.get(state.doc) ?? readPagedChapterWindow(state.doc, nextId);
						const preservesBlocks = joinAuthoredChapters(before).eq(joinAuthoredChapters(authored));
						const verifiesRangeHistory =
							!preservesBlocks &&
							history &&
							neighborTarget &&
							verifiesPagedChapterRangeHistory(transaction, neighborTarget.id, before, authored);
						if (!preservesBlocks && !verifiesRangeHistory) {
							throw new Error('Moving a chapter boundary changed the authored blocks.');
						}
					}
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
					if (verifyHistoryRepair(transaction, nextId, expectedNext)) {
						return true;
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
						if (neighborTarget && authored && neighborStatus === 'ready') {
							const previous = nextVerified;
							const next = authored.next;
							if (next ? !previous || !next.eq(previous) : !!previous) {
								nextVerified = next;
								neighborTarget.onChange(next);
							}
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
