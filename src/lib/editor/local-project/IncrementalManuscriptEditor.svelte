<script lang="ts">
	import { onMount } from 'svelte';
	import { closeHistory, redoDepth, undoDepth } from 'prosemirror-history';
	import { Fragment, type Node } from 'prosemirror-model';
	import { Selection, TextSelection } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import 'prosemirror-view/style/prosemirror.css';
	import type { Chapter } from './project';
	import InsertElementsMount from './InsertElementsMount.svelte';
	import {
		applyElementAction,
		type ElementAction,
		type InsertElementsSlot,
	} from './insert-elements.svelte';
	import {
		applyManuscriptTransaction,
		copyAuthoredSlice,
		createManuscriptEditor,
		readManuscriptSnapshot,
		renameManuscriptChapter,
	} from './manuscript-merge';
	import { nearbyManuscriptLayout, type LayoutReport } from './nearby-manuscript-layout';

	const {
		catalog,
		initialId,
		loadBody,
		onLoaded,
		onEdit,
		onReading,
		onComposition,
		onCurrentChapter,
		elementsSlot,
		paginated = true,
		diagnostics = false,
		navigationDisabled = false,
	}: {
		catalog: readonly Chapter[];
		initialId: string;
		loadBody: (chapter: Chapter) => Promise<Node>;
		onLoaded?: (id: string, doc: Node) => void;
		onEdit?: (outline: readonly Chapter[], bodies: ReadonlyMap<string, Node>) => void;
		onReading?: (active: boolean) => void;
		onComposition?: (active: boolean) => void;
		onCurrentChapter?: (id: string) => void;
		elementsSlot?: InsertElementsSlot;
		paginated?: boolean;
		diagnostics?: boolean;
		navigationDisabled?: boolean;
	} = $props();

	type Intent =
		| { kind: 'jump' | 'retained-jump' | 'neighbor'; index: number }
		| { kind: 'range'; index: number; anchor: number };
	const cache = new Map<number, Node>();
	let host: HTMLDivElement;
	let view: EditorView | undefined;
	let start = 0;
	let end = 0;
	let composing = $state(false);
	let retiredIds = $state.raw<ReadonlySet<string>>(new Set());
	let reportedChapterId: string | undefined;
	let compositionFrame = 0;
	let pending = $state.raw<Intent>();
	let pumping = false;
	let alive = true;

	let message = $state('');
	let report = $state('');
	let saved = $state('');
	let layout: ReturnType<typeof nearbyManuscriptLayout> | undefined;
	let layoutReport = $state.raw<LayoutReport>();
	let wide = $state(false);

	function draft() {
		if (!view) {
			return;
		}
		const { chapters, bodies } = readManuscriptSnapshot(view.state.doc, catalog[start]);
		const outline = [...catalog.slice(0, start), ...chapters, ...catalog.slice(end + 1)];
		return { chapters, bodies, outline };
	}

	function snapshot() {
		const current = draft();
		if (!current) {
			return;
		}
		const { chapters, bodies, outline } = current;
		const edits = Array.from(bodies, ([id, doc]) => ({ id, doc }));
		const changed = edits.filter(({ id, doc }) => {
			const index = catalog.findIndex((chapter) => chapter.id === id);
			return index < 0 || !doc.eq(loadedBody(index));
		});
		const liveIds = new Set(chapters.map(({ id }) => id));
		const retired = catalog.slice(start, end + 1).filter(({ id }) => !liveIds.has(id));
		return {
			outline: outline.map(({ id }) => id),
			edits: changed.map(({ id, doc }) => ({ id, document: doc.toJSON() })),
			retired: retired.map(({ id }) => id),
		};
	}

	function chapterAtSelectionHead(doc: Node, head: number): string {
		const index = doc.resolve(head).index(0);
		const last = Math.min(index, doc.childCount - 1);
		for (let i = last; i >= 0; i--) {
			const block = doc.child(i);
			if (block.type.name === 'chapterBoundary') {
				return block.attrs.nextId;
			}
		}
		return catalog[start].id;
	}

	function publish(): void {
		if (!view) {
			return;
		}
		const { doc, selection } = view.state;
		if (onCurrentChapter && !composing) {
			const id = chapterAtSelectionHead(doc, selection.head);
			if (reportedChapterId !== id) {
				reportedChapterId = id;
				onCurrentChapter(id);
			}
		}
		if (!diagnostics) {
			return;
		}
		report = JSON.stringify({
			window: [start + 1, end + 1],
			anchor: selection.anchor,
			head: selection.head,
			selected: doc.textBetween(selection.from, selection.to, '\n'),
			undo: undoDepth(view.state),
			capture: snapshot(),
		});
	}

	function chapterTextEdge(
		doc: Node,
		first: number,
		id: string,
		edge: 'start' | 'end',
	): number | undefined {
		let chapterId = catalog[first].id;
		let target: number | undefined;
		doc.forEach((node, offset) => {
			if (node.type.name === 'chapterBoundary') {
				chapterId = node.attrs.nextId;
			} else if (chapterId === id && node.isTextblock && (edge === 'end' || target === undefined)) {
				target = offset + 1 + (edge === 'end' ? node.content.size : 0);
			}
		});
		return target;
	}

	function loadedBody(index: number): Node {
		const body = cache.get(index);
		if (!body) {
			throw new Error('The chapter body is not loaded.');
		}
		return body;
	}

	function blocks(first: number, last: number, startsWithMarker: boolean) {
		const schema = view!.state.schema;
		const nodes: Node[] = [];
		for (let index = first; index <= last; index++) {
			if (index > first || startsWithMarker) {
				const { id, title } = catalog[index];
				nodes.push(schema.nodes.chapterBoundary.create({ nextId: id, title }));
			}
			loadedBody(index).forEach((node) => nodes.push(schema.nodeFromJSON(node.toJSON())));
		}
		return Fragment.fromArray(nodes);
	}

	function extendWindow(intent: Intent): void {
		const editor = view!;
		const first = Math.min(start, intent.index);
		const last = Math.max(end, intent.index);
		const tr = editor.state.tr.setMeta('addToHistory', false);
		if (last > end) {
			tr.insert(tr.doc.content.size, blocks(end + 1, last, true));
		}
		if (first < start) {
			const { id, title } = catalog[start];
			const marker = editor.state.schema.nodes.chapterBoundary.create({ nextId: id, title });
			tr.insert(0, blocks(first, start - 1, false).append(Fragment.from(marker)));
		}
		if (intent.kind === 'retained-jump') {
			const head = chapterTextEdge(tr.doc, first, catalog[intent.index].id, 'start');
			if (head === undefined) {
				throw new Error('The destination chapter has no text position.');
			}
			tr.setSelection(TextSelection.create(tr.doc, head)).scrollIntoView();
		}
		start = first;
		end = last;
		editor.updateState(editor.state.apply(tr));
		layout?.sync();
		if (intent.kind === 'retained-jump') {
			editor.focus();
		} else if (intent.kind === 'range') {
			const head = chapterTextEdge(editor.state.doc, start, catalog[intent.index].id, 'end');
			if (head !== undefined) {
				const anchor = tr.mapping.map(intent.anchor, 1);
				const selection = TextSelection.create(editor.state.doc, anchor, head);
				editor.updateState(editor.state.apply(editor.state.tr.setSelection(selection)));
				editor.focus();
			}
		}
		publish();
	}

	function open(index: number): void {
		const chapter = catalog[index];
		const bodies = new Map([[chapter.id, loadedBody(index)]]);
		const { state } = createManuscriptEditor([chapter], bodies);
		start = index;
		end = index;
		if (view) {
			view.updateState(state);
		} else {
			view = new EditorView(host, {
				state,
				attributes: {
					role: 'textbox',
					'aria-label': 'Incremental manuscript',
					'aria-multiline': 'true',
				},
				transformCopied: copyAuthoredSlice,
				handleDOMEvents: {
					compositionstart() {
						cancelAnimationFrame(compositionFrame);
						cancel();
						composing = true;
						onComposition?.(true);
						return false;
					},
					compositionend(editor) {
						compositionFrame = requestAnimationFrame(() => waitForComposition(editor));
						return false;
					},
					copy: blockPendingInput,
					cut: blockPendingInput,
					paste: blockPendingInput,
					beforeinput: blockPendingInput,
					drop: blockPendingInput,
				},
				handleKeyDown: handleKey,
				dispatchTransaction(this: EditorView, transaction) {
					if (transaction.docChanged && pending?.kind === 'range') {
						return;
					}
					if (transaction.docChanged || !transaction.selection.eq(this.state.selection)) {
						cancel();
					}
					this.updateState(applyManuscriptTransaction(this.state, transaction));
					if (transaction.docChanged) {
						if (!composing) {
							layout?.sync();
						}
						publishDraft();
					}
					publish();
				},
			});
		}
		host.scrollTop = 0;
		if (paginated) {
			if (layout) {
				layout.sync();
			} else {
				layout = nearbyManuscriptLayout(
					view,
					host,
					() => composing,
					diagnostics ? (report) => (layoutReport = report) : undefined,
				);
			}
		}
		publish();
	}

	function waitForComposition(editor: EditorView): void {
		if (editor.composing) {
			compositionFrame = requestAnimationFrame(() => waitForComposition(editor));
			return;
		}
		composing = false;
		publishDraft();
		onComposition?.(false);
		layout?.resume();
		publish();
	}

	function publishDraft(): void {
		if (composing) {
			return;
		}
		const current = draft();
		if (current) {
			const retired = catalog.slice(start, end + 1).filter(({ id }) => !current.bodies.has(id));
			retiredIds = new Set(retired.map(({ id }) => id));
			onEdit?.(current.outline, current.bodies);
		}
	}

	function blockPendingInput(_view: EditorView, event: Event): boolean {
		if (pending?.kind !== 'range') {
			return false;
		}
		event.preventDefault();
		return true;
	}

	function handleKey(editor: EditorView, event: KeyboardEvent): boolean {
		if (composing || editor.composing || navigationDisabled) {
			return false;
		}
		if (event.key === 'Escape' && pending) {
			cancel();
			return true;
		}
		if (pending?.kind === 'range' && (event.key === 'Delete' || event.key === 'Backspace')) {
			return true;
		}
		if (
			event.shiftKey &&
			event.key === 'ArrowRight' &&
			end + 1 < catalog.length &&
			editor.state.selection.head === Selection.atEnd(editor.state.doc).head
		) {
			if (!pending) {
				request({ kind: 'neighbor', index: end + 1 });
			}
			return true;
		}
		return false;
	}

	function cancel(): void {
		pending = undefined;
	}

	function request(intent: Intent): void {
		if (navigationDisabled || composing || view?.composing) {
			return;
		}
		message = '';
		pending = intent;
		void pump();
	}

	async function pump(): Promise<void> {
		if (pumping) {
			return;
		}
		pumping = true;
		onReading?.(true);
		try {
			while (alive && pending) {
				const intent = pending;
				try {
					await loadIntent(intent);
				} catch (error) {
					if (pending === intent) {
						message = error instanceof Error ? error.message : String(error);
						cancel();
					}
				}
			}
		} finally {
			pumping = false;
			if (alive) {
				onReading?.(false);
			}
		}
	}

	async function loadIntent(intent: Intent): Promise<void> {
		const contiguous = intent.kind === 'range' || intent.kind === 'retained-jump';
		const first = contiguous ? Math.min(start, intent.index) : intent.index;
		const last = contiguous ? Math.max(end, intent.index) : intent.index;
		for (let index = first; index <= last; index++) {
			if (!cache.has(index)) {
				const { id } = catalog[index];
				const body = await loadBody(catalog[index]);
				if (!alive || pending !== intent) {
					return;
				}
				cache.set(index, body);
				onLoaded?.(id, body);
			}
		}
		if (
			intent.kind === 'range' &&
			(intent.index < start || intent.index > end) &&
			!loadedBody(intent.index).children.some((block) => block.isTextblock)
		) {
			throw new Error(
				'The trial needs a text block in the destination chapter to extend the selection.',
			);
		}
		if (intent.kind === 'jump') {
			open(intent.index);
		} else {
			extendWindow(intent);
		}
		cancel();
	}

	export function navigateChapter(id: string, extend: boolean): void {
		const editor = view;
		if (!alive || navigationDisabled || composing || editor?.composing || retiredIds.has(id)) {
			return;
		}
		const index = catalog.findIndex((chapter) => chapter.id === id);
		if (!editor) {
			if (index >= 0) {
				request({ kind: 'jump', index });
			}
			return;
		}
		const loaded = index < 0 || (index >= start && index <= end);
		if (extend) {
			if (
				!(editor.state.selection instanceof TextSelection) ||
				(loaded && chapterTextEdge(editor.state.doc, start, id, 'end') === undefined)
			) {
				cancel();
				message = 'The trial needs a text position at each end of the selection.';
				return;
			}
			const anchor = editor.state.selection.anchor;
			if (index < 0) {
				const head = chapterTextEdge(editor.state.doc, start, id, 'end')!;
				cancel();
				editor.dispatch(
					editor.state.tr.setSelection(TextSelection.create(editor.state.doc, anchor, head)),
				);
				editor.focus();
				message = '';
			} else {
				request({ kind: 'range', index, anchor });
			}
			return;
		}
		cancel();
		if (loaded) {
			const head = chapterTextEdge(editor.state.doc, start, id, 'start');
			if (head !== undefined) {
				editor.dispatch(
					editor.state.tr
						.setSelection(TextSelection.create(editor.state.doc, head))
						.scrollIntoView(),
				);
				editor.focus();
				message = '';
			} else {
				message = 'The destination chapter has no text position. Scroll to it in the manuscript.';
			}
			return;
		}
		if (undoDepth(editor.state) || redoDepth(editor.state)) {
			request({ kind: 'retained-jump', index });
			return;
		}
		const capture = snapshot();
		const kind =
			capture && (capture.edits.length || capture.retired.length) ? 'retained-jump' : 'jump';
		request({ kind, index });
	}

	function chapterActionTarget(id: string): EditorView | undefined {
		if (!alive || !view || pumping || navigationDisabled || composing || view.composing) {
			return;
		}
		const { doc, selection } = view.state;
		return chapterAtSelectionHead(doc, selection.head) === id ? view : undefined;
	}

	export function addChapterAfter(id: string, chapter: Chapter): void {
		const editor = chapterActionTarget(id);
		if (!editor) {
			return;
		}
		const { state } = editor;
		const { doc, selection } = state;
		let boundary = doc.content.size;
		doc.forEach((node, offset) => {
			if (offset > selection.head && offset < boundary && node.type.name === 'chapterBoundary') {
				boundary = offset;
			}
		});
		const marker = state.schema.nodes.chapterBoundary.create({
			nextId: chapter.id,
			title: chapter.title,
		});
		const paragraph = state.schema.nodes.paragraph.create();
		const tr = state.tr.insert(boundary, [marker, paragraph]);
		tr.setSelection(TextSelection.create(tr.doc, boundary + marker.nodeSize + 1)).scrollIntoView();
		editor.dispatch(closeHistory(tr));
		editor.dispatch(closeHistory(editor.state.tr));
		editor.focus();
	}

	export function renameChapter(id: string, title: string): void {
		const editor = chapterActionTarget(id);
		if (!editor) {
			return;
		}
		editor.dispatch(renameManuscriptChapter(editor.state, id, title));
		editor.dispatch(closeHistory(editor.state.tr));
		editor.focus();
	}

	function runElement(action: ElementAction): void {
		if (view && !composing && !view.composing && pending?.kind !== 'range') {
			applyElementAction(view, action);
		}
	}

	function loadNearEnd(event: WheelEvent): void {
		if (event.deltaY <= 0 || pending || !view || end + 1 >= catalog.length) {
			return;
		}
		if (host.scrollTop + host.clientHeight + event.deltaY >= host.scrollHeight - 24) {
			request({ kind: 'neighbor', index: end + 1 });
		}
	}

	onMount(() => {
		const index = catalog.findIndex(({ id }) => id === initialId);
		if (index >= 0) {
			request({ kind: 'jump', index });
		}
		return () => {
			alive = false;
			cancel();
			cancelAnimationFrame(compositionFrame);
			layout?.destroy();
			view?.destroy();
		};
	});
</script>

{#if diagnostics}
	<nav aria-label="Chapter destinations">
		{#each catalog as chapter (chapter.id)}
			{#if !retiredIds.has(chapter.id)}
				<button
					type="button"
					onmousedown={(event) => event.preventDefault()}
					disabled={navigationDisabled || composing}
					onclick={(event) => navigateChapter(chapter.id, event.shiftKey)}>{chapter.title}</button
				>
			{/if}
		{/each}
	</nav>
{/if}

{#if pending}
	<p role="status">{pending.kind === 'range' ? 'Loading selection…' : 'Loading chapter…'}</p>
	<button type="button" onmousedown={(event) => event.preventDefault()} onclick={cancel}
		>Cancel loading</button
	>
{/if}
{#if message}<p role="alert">{message}</p>{/if}
{#if paginated}
	<button
		type="button"
		onmousedown={(event) => event.preventDefault()}
		disabled={composing}
		onclick={() => (wide = !wide)}>{wide ? 'Use narrow pages' : 'Use wide pages'}</button
	>
	{#if diagnostics}
		<button
			type="button"
			onmousedown={(event) => event.preventDefault()}
			onclick={() => layout?.hold()}>Hold next layout</button
		>
		{#if layoutReport?.held}
			<button
				type="button"
				onmousedown={(event) => event.preventDefault()}
				onclick={() => layout?.release()}>Release layout</button
			>
		{/if}
		<output data-testid="layout-report">{JSON.stringify(layoutReport)}</output>
	{/if}
{/if}
<InsertElementsMount
	slot={elementsSlot}
	locked={composing || pending?.kind === 'range'}
	run={runElement}
/>
<div
	class="viewport"
	class:wide
	class:desktop={!diagnostics}
	bind:this={host}
	onwheel={loadNearEnd}
></div>
{#if diagnostics}
	<button type="button" onclick={() => (saved = JSON.stringify(snapshot()))}>Capture Save</button>
	<output data-testid="report">{report}</output>
	<output data-testid="capture">{saved}</output>
{/if}

<style>
	.viewport {
		height: 12rem;
		width: 27rem;
		overflow: auto;
		overflow-anchor: none;
	}
	.viewport.desktop {
		height: clamp(16rem, 55vh, 40rem);
		max-width: 100%;
		border: 1px solid currentColor;
	}

	.viewport.wide {
		width: 38rem;
	}
	.viewport :global([data-stacked-page-gap]) {
		display: block;
		height: 40px;
		border-block: 1px solid #aaa;
		pointer-events: none;
		user-select: none;
	}
	.viewport :global(.ProseMirror) {
		padding: 0.5rem;
		font: 16px / 32px monospace;
	}
	.viewport :global([data-chapter-boundary]) {
		border-block-start: 1px dashed;
	}
	output {
		display: block;
	}
</style>
