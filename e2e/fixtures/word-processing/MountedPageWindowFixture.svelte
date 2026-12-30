<script lang="ts">
	import { flushSync, onMount } from 'svelte';
	import type { Node, Slice } from 'prosemirror-model';
	import { EditorState, TextSelection } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import {
		chapterPaginationProvenance,
		copyPagedSelection,
		createPagedManuscriptReader,
		pagedChapterSchema as schema,
		pagedChapterAt,
		pagedChapterDestination,
	} from '$lib/editor/local-project/paged-chapter-model';
	import { normalizePageIndexes } from '$lib/editor/prosemirror/view/page-indexes';
	import { PageLayoutManager } from '$lib/editor/state/pagination/page-layout.svelte';
	import { editMountedPageRange, type RangeEdit } from './mounted-page-window-edits';

	import {
		captureEndpoint,
		matchRevisionEndpoint,
		restoreEndpoint,
	} from '$lib/editor/local-project/paged-chapter-endpoints';

	const {
		windowed,
		logicalSelection,
		remapProbe,
	}: { windowed: boolean; logicalSelection: boolean; remapProbe: boolean } = $props();

	const pageCount = 256;
	const splitPage = 127;
	let ids = Array.from({ length: 32 }, (_, index) => String(index + 1));
	const word = 'lighthouse';
	const italic = schema.marks.italic.create();
	const pages = Array.from({ length: pageCount }, (_, page) => {
		const count = page === splitPage ? (remapProbe ? 1 : 53) : 24;
		const paragraphs = Array.from({ length: count }, (_, index) =>
			schema.nodes.paragraph.create(null, [
				schema.text(`Page ${page + 1}, paragraph ${index + 1}: `),
				schema.text(
					remapProbe && page === splitPage ? `${word} harbor wall. `.repeat(220).trimEnd() : word,
					[italic],
				),
			]),
		);
		const chapterStart = page % 8 === 0 ? ids[page / 8] : null;
		return schema.nodes.page.create({ index: page, chapterStart }, paragraphs);
	});
	let manuscript = schema.topNodeType.createChecked(null, pages);
	const read = createPagedManuscriptReader();
	const original = read(manuscript, ids);
	const unflowed = manuscript;
	let paperHeight = $state(500);
	const pitch = $derived(paperHeight + 16);
	let remapReport = $state<{
		height: number;
		anchorPage: number;
		fragmentOffset: number;
		backward: boolean;
		endpointMs: number;
	}>();
	const layout = new PageLayoutManager(chapterPaginationProvenance());
	let viewport: HTMLDivElement;
	let host: HTMLDivElement;
	let view: EditorView;
	let range = $state({ from: 0, to: 0, total: pageCount });
	let anchor = 2;
	let head = 2;
	let split = $state<{
		pagesBefore: number;
		pagesAfter: number;
		paragraphsBefore: number;
		paragraphsAfter: number;
		stepMs: number;
		updateMs: number;
		authoredUnchanged: boolean;
	}>();
	let updateMs = 0;
	let allowLayout = false;
	type Revision = { doc: Node; ids: string[]; anchor: number; head: number; scrollTop: number };
	const revisions = new Map<string, Revision>();
	let revisionNames = $state<string[]>([]);
	let currentRevision = $state('Original');
	let editReport = $state<{
		kind: RangeEdit['kind'];
		chapters: number;
		survivor: string;
		body: object;
		verifyMs: number;
		mountMs: number;
		clipboard?: { serializeMs: number; writeMs: number };
		editMs: number;
	}>();
	let issue = $state('');
	let carriedSelection = $state<{ kind: 'preserved' | 'fallback'; chapter: string }>();
	let selectionUpdateMs = $state(0);

	function offset(index: number): number {
		let position = 0;
		for (let page = 0; page < index; page++) {
			position += manuscript.child(page).nodeSize;
		}
		return position;
	}

	function visibleRange(scrollTop = viewport.scrollTop) {
		const total = manuscript.childCount;
		if (!windowed) {
			return { from: 0, to: total, total };
		}
		const first = Math.min(total - 1, Math.floor(scrollTop / pitch));
		let from = Math.max(0, first - 2);
		let to = Math.min(total, first + 5);
		if (!logicalSelection && anchor !== head) {
			const anchorPage = manuscript.resolve(anchor).index(0);
			const headPage = manuscript.resolve(head).index(0);
			from = Math.min(from, anchorPage, headPage);
			to = Math.max(to, anchorPage + 1, headPage + 1);
		}
		return { from, to, total };
	}

	function makeState(from: number, to: number): EditorState {
		const doc = schema.topNodeType.createChecked(null, manuscript.children.slice(from, to));
		const start = offset(from);
		const end = start + doc.content.size;
		const hasSelection = Math.min(anchor, head) > start && Math.max(anchor, head) < end;
		let selection = hasSelection
			? TextSelection.create(doc, anchor - start, head - start)
			: undefined;
		if (
			logicalSelection &&
			!hasSelection &&
			Math.max(anchor, head) > start &&
			Math.min(anchor, head) < end
		) {
			const first = TextSelection.atStart(doc).head;
			const last = TextSelection.atEnd(doc).head;
			const local = (position: number) => Math.max(first, Math.min(last, position - start));
			selection = TextSelection.create(doc, local(anchor), local(head));
		}
		return EditorState.create({ doc, selection });
	}

	function render(force = false, scrollTop = viewport.scrollTop): void {
		const next = visibleRange(scrollTop);
		if (force || next.from !== range.from || next.to !== range.to) {
			range = next;
			view.updateState(makeState(next.from, next.to));
		}
	}

	function scroll(): void {
		render();
	}

	function selectAtPointer(event: MouseEvent, extend: boolean): boolean {
		const hit = view.posAtCoords({ left: event.clientX, top: event.clientY });
		if (!hit) {
			return false;
		}
		const target = TextSelection.near(view.state.doc.resolve(hit.pos));
		head = offset(range.from) + target.head;
		if (!extend) {
			anchor = head;
		}
		event.preventDefault();
		const started = performance.now();
		render(true);
		view.focus();
		if (extend) {
			selectionUpdateMs = performance.now() - started;
		}
		return true;
	}

	function copy(event: ClipboardEvent): boolean {
		const clipboard = event.clipboardData;
		const selection = logicalSelection
			? TextSelection.create(manuscript, anchor, head)
			: view.state.selection;
		const selected = copyPagedSelection(selection);
		if (!clipboard || !selected) {
			return false;
		}
		writeClipboard(clipboard, selected);
		event.preventDefault();
		return true;
	}

	function writeClipboard(clipboard: DataTransfer, slice: Slice) {
		const started = performance.now();
		const { dom, text } = view.serializeForClipboard(slice);
		const html = dom.innerHTML;
		const serialized = performance.now();
		clipboard.setData('text/plain', text);
		clipboard.setData('text/html', html);
		return { serializeMs: serialized - started, writeMs: performance.now() - serialized };
	}

	function snapshot(): Revision {
		return { doc: manuscript, ids, anchor, head, scrollTop: viewport.scrollTop };
	}

	function showPosition(scrollTop: number): void {
		flushSync(() => render(true, scrollTop));
		view.focus();
		viewport.scrollTop = scrollTop;
	}

	function visitRevision(name: string): void {
		const revision = revisions.get(name);
		if (!revision) {
			return;
		}
		manuscript = revision.doc;
		ids = revision.ids;
		anchor = revision.anchor;
		head = revision.head;
		currentRevision = name;
		showPosition(revision.scrollTop);
	}

	function carrySelectionToRevision(name: string): void {
		const revision = revisions.get(name);
		if (!revision) {
			return;
		}
		const before = read(manuscript, ids);
		const after = read(revision.doc, revision.ids);
		const resolve = (position: number) => {
			const captured = captureEndpoint(manuscript.resolve(position));
			const matched = captured && matchRevisionEndpoint(captured, before, after);
			return matched && restoreEndpoint(revision.doc, matched);
		};
		const nextAnchor = resolve(anchor);
		const nextHead = resolve(head);
		const preserved =
			nextAnchor !== undefined &&
			nextHead !== undefined &&
			Math.sign(nextAnchor - nextHead) === Math.sign(anchor - head);
		const currentChapter = pagedChapterAt(manuscript.resolve(head), ids[0]);
		const savedChapter = pagedChapterAt(revision.doc.resolve(revision.head), revision.ids[0]);
		const fallbackChapter = after.has(currentChapter) ? currentChapter : savedChapter;
		const destination = pagedChapterDestination(revision.doc, revision.ids[0], fallbackChapter);
		const fallback = destination?.text ?? revision.head;
		manuscript = revision.doc;
		ids = revision.ids;
		anchor = preserved ? nextAnchor : fallback;
		head = preserved ? nextHead : fallback;
		currentRevision = name;
		const position = manuscript.resolve(head);
		carriedSelection = {
			kind: preserved ? 'preserved' : 'fallback',
			chapter: pagedChapterAt(position, ids[0]),
		};
		showPosition(position.index(0) * pitch);
	}

	function editSelection(edit: RangeEdit, clipboard?: DataTransfer): boolean {
		const previous = snapshot();
		const start = performance.now();
		try {
			const result = editMountedPageRange(manuscript, ids, anchor, head, edit);
			if (!result) {
				issue = 'This selection is not a verified cross-chapter range.';
				return true;
			}
			const verifyMs = performance.now() - start;
			const clipboardTiming =
				clipboard && result.clipboard ? writeClipboard(clipboard, result.clipboard) : undefined;
			if (!revisions.has('Original')) {
				revisions.set('Original', previous);
			}
			manuscript = result.transaction.doc;
			ids = result.ids;
			anchor = result.transaction.selection.anchor;
			head = result.transaction.selection.head;
			const mountStarted = performance.now();
			showPosition(manuscript.resolve(head).index(0) * pitch);
			const mountMs = performance.now() - mountStarted;
			currentRevision = edit.kind;
			revisions.set(edit.kind, snapshot());
			revisionNames = [...revisions.keys()];
			editReport = {
				kind: edit.kind,
				chapters: ids.length,
				survivor: result.survivor,
				body: result.body.toJSON(),
				verifyMs,
				mountMs,
				clipboard: clipboardTiming,
				editMs: performance.now() - start,
			};
			issue = '';
		} catch (error) {
			issue = String(error);
		}
		return true;
	}

	function seedRemapSelection(): void {
		anchor = offset(splitPage) + 2 + 2600;
		head = offset(2) + 2;
		showPosition(splitPage * pitch);
	}

	function repaginateSelection(height: number): void {
		const before = snapshot();
		const previousHeight = paperHeight;
		let endpointMs = 0;
		try {
			const captureStarted = performance.now();
			const start = captureEndpoint(manuscript.resolve(anchor));
			const end = captureEndpoint(manuscript.resolve(head));
			endpointMs += performance.now() - captureStarted;
			if (!start || !end) {
				throw new Error('Both selection endpoints must be in authored text.');
			}
			// Rebuild from the same source instead of mapping a transaction from the previous view.
			manuscript = unflowed;
			anchor = head = offset(splitPage) + 2;
			flushSync(() => {
				paperHeight = height;
			});
			showPosition(splitPage * pitch);
			allowLayout = true;
			const delta = layout.paginate(view, splitPage - range.from);
			allowLayout = false;
			const bodies = read(manuscript, ids);
			if (
				delta !== 1 ||
				!ids.every((id) => {
					const body = bodies.get(id);
					return !!body && original.get(id)?.eq(body);
				})
			) {
				throw new Error('The new projection did not preserve the authored chapters.');
			}
			const restoreStarted = performance.now();
			const restoredAnchor = restoreEndpoint(manuscript, start);
			const restoredHead = restoreEndpoint(manuscript, end);
			endpointMs += performance.now() - restoreStarted;
			if (restoredAnchor === undefined || restoredHead === undefined) {
				throw new Error('The new projection did not contain both selection endpoints.');
			}
			anchor = restoredAnchor;
			head = restoredHead;
			const position = manuscript.resolve(anchor);
			const anchorPage = position.index(0);
			showPosition(anchorPage * pitch);
			remapReport = {
				height,
				anchorPage,
				fragmentOffset: position.parentOffset,
				backward: anchor > head,
				endpointMs,
			};
			issue = '';
		} catch (error) {
			allowLayout = false;
			manuscript = before.doc;
			anchor = before.anchor;
			head = before.head;
			flushSync(() => {
				paperHeight = previousHeight;
			});
			showPosition(before.scrollTop);
			issue = String(error);
		}
	}

	function runSplit(): void {
		const local = splitPage - range.from;
		// Put the caret in a paragraph that will move to the newly inserted page.
		const position = offset(splitPage + 1) - offset(range.from) - 2;
		view.focus();
		view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, position)));
		const pagesBefore = view.state.doc.childCount;
		const paragraphsBefore = view.state.doc.child(local).childCount;
		allowLayout = true;
		const start = performance.now();
		try {
			layout.paginate(view, local);
		} finally {
			allowLayout = false;
		}
		const stepMs = performance.now() - start;
		const next = read(manuscript, ids);
		const authoredUnchanged = ids.every((id) => {
			const before = original.get(id);
			const after = next.get(id);
			return !!before && !!after && before.eq(after);
		});
		split = {
			pagesBefore,
			pagesAfter: view.state.doc.childCount,
			paragraphsBefore,
			paragraphsAfter: view.state.doc.child(local).childCount,
			stepMs,
			updateMs,
			authoredUnchanged,
		};
	}

	onMount(() => {
		range = visibleRange();
		view = new EditorView(host, {
			state: makeState(range.from, range.to),
			attributes: { role: 'textbox', 'aria-label': 'Mounted manuscript' },

			handlePaste: (_view, _event, slice) => editSelection({ kind: 'Paste', slice }),
			handleKeyDown: (_view, event) => {
				if (
					!/^[a-z]$/i.test(event.key) ||
					event.metaKey ||
					event.ctrlKey ||
					event.altKey ||
					event.isComposing ||
					anchor === head
				) {
					return false;
				}
				return editSelection({ kind: 'Replace', text: event.key });
			},
			handleDOMEvents: {
				mousedown: (_view, event) => event.button === 0 && selectAtPointer(event, event.shiftKey),
				mousemove: (_view, event) => event.buttons === 1 && selectAtPointer(event, true),
				copy: (_view, event) => copy(event),
				cut: (_view, event) => {
					event.preventDefault();
					return editSelection({ kind: 'Cut' }, event.clipboardData ?? undefined);
				},
			},
			dispatchTransaction(transaction) {
				if (transaction.docChanged && !allowLayout) {
					return;
				}
				const start = offset(range.from);
				if (transaction.docChanged) {
					normalizePageIndexes(transaction);
				}
				const next = view.state.apply(transaction);
				const updateStarted = performance.now();
				view.updateState(next);
				updateMs = performance.now() - updateStarted;
				anchor = start + next.selection.anchor;
				head = start + next.selection.head;
				if (transaction.docChanged) {
					const before = manuscript.children.slice(0, range.from);
					const after = manuscript.children.slice(range.to);
					manuscript = schema.topNodeType.createChecked(null, [
						...before,
						...next.doc.children,
						...after,
					]);
					range = {
						from: range.from,
						to: range.from + next.doc.childCount,
						total: manuscript.childCount,
					};
				}
			},
		});
		return () => view.destroy();
	});
</script>

<button onclick={runSplit} disabled={!!split || range.from > splitPage || range.to <= splitPage + 1}
	>Split overflowing page</button
>
{#if remapProbe}
	<button onclick={seedRemapSelection}>Select authored range</button>
	<button onclick={() => repaginateSelection(340)}>Use shorter pages</button>
	<button onclick={() => repaginateSelection(500)}>Restore page height</button>
	<output data-testid="remap-report">{JSON.stringify(remapReport ?? null)}</output>
{/if}
<output data-testid="mount-report">{JSON.stringify(range)}</output>
<output data-testid="split-report">{JSON.stringify(split ?? null)}</output>
<output data-testid="current-fixture-revision">{currentRevision}</output>
<output hidden data-testid="selection-update">{selectionUpdateMs}</output>
<output hidden data-testid="carried-selection">{JSON.stringify(carriedSelection ?? null)}</output>
<output hidden data-testid="edit-report">{JSON.stringify(editReport ?? null)}</output>
{#if issue}<p role="alert">{issue}</p>{/if}
{#each revisionNames as name (name)}
	<button onclick={() => visitRevision(name)}>Visit {name}</button>
	{#if logicalSelection}
		<button onclick={() => carrySelectionToRevision(name)}>Carry selection to {name}</button>
	{/if}
{/each}
<div
	class="viewport"
	data-testid="mounted-manuscript-viewport"
	bind:this={viewport}
	style:--paper-height={`${paperHeight}px`}
	onscroll={scroll}
>
	<div aria-hidden="true" style:height={`${range.from * pitch}px`}></div>
	<div bind:this={host}></div>
	<div aria-hidden="true" style:height={`${(range.total - range.to) * pitch}px`}></div>
</div>

<style>
	.viewport {
		height: 620px;
		overflow: auto;
		overflow-anchor: none;
	}
	.viewport :global(.ProseMirror) {
		display: flow-root;
		font: 16px / 16px monospace;
	}
	.viewport :global(.prosemirror-page) {
		box-sizing: border-box;
		width: 680px;
		height: var(--paper-height);
		padding: 24px;
		margin: 0 auto 16px;
		border: 1px solid;
		overflow: clip;
	}
	.viewport :global(.prosemirror-page > p) {
		margin: 0;
		text-indent: 0;
	}
</style>
