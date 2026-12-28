<script lang="ts">
	import { onMount } from 'svelte';
	import { closeHistory, redoDepth, undoDepth } from 'prosemirror-history';
	import { Fragment, type Node, type Slice } from 'prosemirror-model';
	import { NodeSelection, Selection, TextSelection, type Transaction } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import 'prosemirror-view/style/prosemirror.css';
	import type { Chapter } from './project';
	import {
		applyManuscriptTransaction,
		copyAuthoredSlice,
		createManuscriptEditor,
		moveManuscriptChapter,
		prepareManuscriptTrialPaste,
		readManuscriptSnapshot,
		renameManuscriptChapter,
	} from './manuscript-merge';
	import { manuscriptPaginationTrial } from './manuscript-pagination-trial';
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
		fill = false,
		paginated = true,
		diagnostics = false,
		paginationTrial = false,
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
		fill?: boolean;
		paginated?: boolean;
		diagnostics?: boolean;
		paginationTrial?: boolean;
		navigationDisabled?: boolean;
	} = $props();

	type Intent =
		| { kind: 'jump' | 'retained-jump' | 'neighbor'; index: number }
		| { kind: 'range'; index: number; anchor: number }
		| MoveIntent;
	type MoveIntent = {
		kind: 'move';
		sourceId: string;
		destinationId: string;
		placement: 'before' | 'after';
		first: number;
		last: number;
	};
	const progressDelayMs = 200;
	const loadingLabel = {
		jump: 'Loading chapter…',
		neighbor: 'Loading chapter…',
		'retained-jump': 'Loading chapters for jump…',
		range: 'Loading selection…',
		move: 'Loading chapters for move…',
	} satisfies Record<Intent['kind'], string>;
	type ReadProgress = { loaded: number; total: number };
	const cache = new Map<number, Node>();
	type ScrollAnchor = { position: number; top: number };
	let host: HTMLDivElement;
	let scrollTail = 0;
	let view = $state.raw<EditorView>();
	let openingIndex = $state(-1);
	let start = 0;
	let end = 0;
	let composing = $state(false);
	let retiredIds = $state.raw<ReadonlySet<string>>(new Set());
	let reportedChapterId: string | undefined;
	let compositionFrame = 0;
	let pending = $state.raw<Intent>();
	let pumping = $state(false);
	let readingBody = $state(false);
	let showProgress = $state(false);
	let progress = $state.raw<ReadProgress>();
	let progressTimer: number | undefined;
	let alive = true;

	let message = $state('');
	let report = $state('');
	let saved = $state('');
	let layout: ReturnType<typeof nearbyManuscriptLayout> | undefined;
	let trial: ReturnType<typeof manuscriptPaginationTrial> | undefined;
	let stageMount = $state<HTMLDivElement>();
	let trialStatus = $state<'pending' | 'ready' | 'failed'>('pending');
	let layoutReport = $state.raw<LayoutReport>();
	let wide = $state(false);

	function draft() {
		if (!view) {
			return;
		}
		const { chapters, bodies } = readManuscriptSnapshot(view.state.doc);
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
		throw new Error('The manuscript is missing its chapter identity.');
	}

	function publish(): void {
		if (!view) {
			return;
		}
		const { doc, selection } = view.state;
		if (onCurrentChapter && !composing) {
			const position = selection instanceof NodeSelection ? selection.from : selection.head;
			const id = chapterAtSelectionHead(doc, position);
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

	function chapterTextEdge(doc: Node, id: string, edge: 'start' | 'end'): number | undefined {
		let chapterId: string | undefined;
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

	function blocks(first: number, last: number, readBody: (index: number) => Node) {
		const schema = view!.state.schema;
		const nodes: Node[] = [];
		for (let index = first; index <= last; index++) {
			const { id, title } = catalog[index];
			nodes.push(schema.nodes.chapterBoundary.create({ nextId: id, title }));
			readBody(index).forEach((node) => nodes.push(schema.nodeFromJSON(node.toJSON())));
		}
		return Fragment.fromArray(nodes);
	}

	function windowTransaction(first: number, last: number, readBody = loadedBody): Transaction {
		const tr = view!.state.tr.setMeta('addToHistory', false);
		if (last > end) {
			tr.insert(tr.doc.content.size, blocks(end + 1, last, readBody));
		}
		if (first < start) {
			tr.insert(0, blocks(first, start - 1, readBody));
		}
		return tr;
	}

	function captureScrollAnchor(editor: EditorView): ScrollAnchor {
		const viewport = host.getBoundingClientRect();
		const hit = editor.posAtCoords({ left: viewport.left + 18, top: viewport.top + 8 });
		// The leading chapter marker is hidden until an earlier chapter is inserted.
		const firstBody = editor.state.doc.firstChild!.nodeSize;
		const position = Math.max(hit?.pos ?? firstBody, firstBody);
		return { position, top: editor.coordsAtPos(position, 1).top - viewport.top };
	}

	function setScrollTail(size: number): void {
		if (scrollTail !== size) {
			scrollTail = size;
			host.style.setProperty('--chapter-scroll-tail', `${size}px`);
		}
	}

	function restoreScrollAnchor(editor: EditorView, tr: Transaction, anchor: ScrollAnchor): void {
		const position = tr.mapping.map(anchor.position, 1);
		const top = editor.coordsAtPos(position, 1).top - host.getBoundingClientRect().top;
		const scroll = Math.max(0, host.scrollTop + top - anchor.top);
		// For short chapters, reserve visual space so the browser can keep the old text at the top.
		const neededTail = scroll > 0 ? scroll + host.clientHeight - editor.dom.offsetHeight : 0;
		setScrollTail(Math.max(0, Math.ceil(neededTail)));
		host.scrollTop = scroll;
	}

	function extendWindow(intent: Exclude<Intent, MoveIntent>): void {
		const editor = view!;
		const first = Math.min(start, intent.index);
		const last = Math.max(end, intent.index);
		const tr = windowTransaction(first, last);
		if (intent.kind === 'retained-jump') {
			const head = chapterTextEdge(tr.doc, catalog[intent.index].id, 'start');
			if (head === undefined) {
				throw new Error('The destination chapter has no text position.');
			}
			tr.setSelection(TextSelection.create(tr.doc, head)).scrollIntoView();
		}
		const keepScroll = intent.kind === 'neighbor' && (first < start || scrollTail > 0);
		const anchor = keepScroll ? captureScrollAnchor(editor) : undefined;
		start = first;
		end = last;
		editor.updateState(editor.state.apply(tr));
		if (anchor) {
			restoreScrollAnchor(editor, tr, anchor);
		}
		syncLayout();
		if (intent.kind === 'retained-jump') {
			editor.focus();
		} else if (intent.kind === 'range') {
			const head = chapterTextEdge(editor.state.doc, catalog[intent.index].id, 'end');
			if (head !== undefined) {
				const anchor = tr.mapping.map(intent.anchor, 1);
				const selection = TextSelection.create(editor.state.doc, anchor, head);
				editor.updateState(editor.state.apply(editor.state.tr.setSelection(selection)));
				editor.focus();
			}
		}
		publish();
	}

	function syncLayout(): void {
		layout?.sync();
		trial?.sync();
	}

	function trialSelectionMatches(editor: EditorView): boolean {
		const selection = editor.dom.ownerDocument.getSelection();
		if (
			!selection?.anchorNode ||
			!selection.focusNode ||
			!editor.dom.contains(selection.anchorNode) ||
			!editor.dom.contains(selection.focusNode)
		) {
			return false;
		}
		const anchor = editor.posAtDOM(selection.anchorNode, selection.anchorOffset);
		const head = editor.posAtDOM(selection.focusNode, selection.focusOffset);
		return anchor === editor.state.selection.anchor && head === editor.state.selection.head;
	}

	function pasteIntoTrial(editor: EditorView, _event: ClipboardEvent, slice: Slice): boolean {
		if (composing || editor.composing) {
			return false;
		}
		if (!trialSelectionMatches(editor)) {
			message =
				'The paste selection is not ready. Select the text or place the caret and try again.';
			return true;
		}
		const proposal = prepareManuscriptTrialPaste(editor.state, slice);
		if (!proposal) {
			message = 'This pagination trial cannot apply that paste. The draft was not changed.';
			return true;
		}
		message = '';
		editor.dispatch(proposal);
		return true;
	}

	function open(index: number): void {
		const chapter = catalog[index];
		const bodies = new Map([[chapter.id, loadedBody(index)]]);
		const { state } = createManuscriptEditor([chapter], bodies, true);
		start = index;
		end = index;
		if (view) {
			view.updateState(state);
		} else {
			view = new EditorView(host, {
				state,
				attributes: {
					role: 'textbox',
					'aria-label': diagnostics ? 'Incremental manuscript' : 'Manuscript',
					'aria-multiline': 'true',
				},
				transformCopied: copyAuthoredSlice,
				...(paginationTrial && { handlePaste: pasteIntoTrial }),
				handleDOMEvents: {
					compositionstart() {
						cancelAnimationFrame(compositionFrame);
						cancel();
						composing = true;
						trial?.pause();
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
							syncLayout();
						}
						publishDraft();
					}
					publish();
				},
			});
		}
		setScrollTail(0);
		host.scrollTop = 0;
		if (paginationTrial && stageMount) {
			if (trial) {
				trial.sync();
			} else {
				trial = manuscriptPaginationTrial(
					view,
					stageMount,
					() => composing,
					(status) => {
						trialStatus = status;
					},
				);
			}
		} else if (paginated) {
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
		trial?.sync();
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
		const { doc, selection } = editor.state;
		if (paginationTrial && selection.empty) {
			const forward = event.key === 'Delete' && end + 1 < catalog.length;
			const backward = event.key === 'Backspace' && start > 0;
			if (
				(forward && selection.head === Selection.atEnd(doc).head) ||
				(backward && selection.head === Selection.atStart(doc).head)
			) {
				message = 'Load the adjacent chapter before merging across this edge.';
				return true;
			}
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

	function resetProgress(): void {
		window.clearTimeout(progressTimer);
		showProgress = false;
		progress = undefined;
	}

	function cancel(): void {
		pending = undefined;
		if (!readingBody) {
			resetProgress();
		}
	}

	function request(intent: Intent): void {
		if (!alive || navigationDisabled || composing || view?.composing) {
			return;
		}
		if (!view && intent.kind === 'jump') {
			openingIndex = intent.index;
		}
		message = '';
		resetProgress();
		pending = intent;
		progressTimer = window.setTimeout(() => {
			showProgress = alive && (pending === intent || readingBody);
		}, progressDelayMs);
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
						const detail = error instanceof Error ? error.message : String(error);
						message = view ? detail : `Could not load the chapter: ${detail}`;
						cancel();
					}
				}
			}
		} finally {
			pumping = false;
			resetProgress();
			if (alive) {
				onReading?.(false);
			}
		}
	}

	function admitBody(index: number, body: Node): void {
		cache.set(index, body);
		onLoaded?.(catalog[index].id, body);
	}

	function readSpan(intent: Intent): { first: number; last: number } {
		if (intent.kind === 'move') {
			return intent;
		}
		const { index } = intent;
		if (intent.kind === 'range' || intent.kind === 'retained-jump') {
			return { first: Math.min(start, index), last: Math.max(end, index) };
		}
		return { first: index, last: index };
	}

	async function readBody(index: number): Promise<Node> {
		readingBody = true;
		try {
			return await loadBody(catalog[index]);
		} finally {
			readingBody = false;
		}
	}

	async function loadIntent(intent: Intent): Promise<void> {
		const { first, last } = readSpan(intent);
		const missing: number[] = [];
		for (let index = first; index <= last; index++) {
			if (!cache.has(index)) {
				missing.push(index);
			}
		}
		const total = missing.length;
		progress = { loaded: 0, total };
		const staged = new Map<number, Node>();
		let loaded = 0;
		for (const index of missing) {
			const body = await readBody(index);
			if (!alive || pending !== intent) {
				return;
			}
			if (intent.kind === 'move') {
				staged.set(index, body);
			} else {
				admitBody(index, body);
			}
			loaded++;
			progress = { loaded, total };
		}
		if (intent.kind === 'move') {
			commitMove(intent, staged);
			cancel();
			return;
		}
		if (
			intent.kind === 'range' &&
			(intent.index < start || intent.index > end) &&
			!loadedBody(intent.index).children.some((block) => block.isTextblock)
		) {
			throw new Error('The destination chapter needs a text block to extend the selection.');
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
				(loaded && chapterTextEdge(editor.state.doc, id, 'end') === undefined)
			) {
				cancel();
				message = 'The editor needs a text position at each end of the selection.';
				return;
			}
			const anchor = editor.state.selection.anchor;
			if (index < 0) {
				const head = chapterTextEdge(editor.state.doc, id, 'end')!;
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
			const head = chapterTextEdge(editor.state.doc, id, 'start');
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

	export function moveChapter(
		sourceId: string,
		destinationId: string,
		placement: MoveIntent['placement'],
	): void {
		if (!alive || !view || pumping || sourceId === destinationId) {
			return;
		}
		let first = start;
		let last = end;
		for (const id of [sourceId, destinationId]) {
			if (retiredIds.has(id)) {
				return;
			}
			const index = catalog.findIndex((chapter) => chapter.id === id);
			if (index >= 0) {
				first = Math.min(first, index);
				last = Math.max(last, index);
			}
		}
		request({ kind: 'move', sourceId, destinationId, placement, first, last });
	}

	function commitMove(intent: MoveIntent, staged: ReadonlyMap<number, Node>): void {
		const editor = view!;
		const { first, last, sourceId, destinationId, placement } = intent;
		const load = windowTransaction(first, last, (index) => staged.get(index) ?? loadedBody(index));
		// Stage the history mapping too. An invalid move must not mount any of the new chapters.
		const loaded = load.docChanged ? editor.state.apply(load) : editor.state;
		const move = moveManuscriptChapter(loaded, sourceId, destinationId, placement);
		if (!move) {
			return;
		}
		const next = applyManuscriptTransaction(loaded, move);
		for (const [index, body] of staged) {
			admitBody(index, body);
		}
		start = first;
		end = last;
		editor.updateState(next);
		syncLayout();
		publishDraft();
		publish();
		editor.focus();
	}

	function chapterActionTarget(id: string): EditorView | undefined {
		if (!alive || !view || pumping || navigationDisabled || composing || view.composing) {
			return;
		}
		const { doc, selection } = view.state;
		const position = selection instanceof NodeSelection ? selection.from : selection.head;
		return chapterAtSelectionHead(doc, position) === id ? view : undefined;
	}

	export function addChapterAfter(id: string, chapter: Chapter): void {
		const editor = chapterActionTarget(id);
		if (!editor) {
			return;
		}
		const { state } = editor;
		const { doc, selection } = state;
		const position = selection instanceof NodeSelection ? selection.from : selection.head;
		let boundary = doc.content.size;
		doc.forEach((node, offset) => {
			if (offset > position && offset < boundary && node.type.name === 'chapterBoundary') {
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

	function loadNearEdge(event: WheelEvent): void {
		if (pending || pumping || !view || event.deltaY === 0) {
			return;
		}
		const threshold = 24;
		const scroll = host.scrollTop + event.deltaY;
		if (event.deltaY < 0 && start > 0 && scroll <= threshold) {
			request({ kind: 'neighbor', index: start - 1 });
		} else if (
			event.deltaY > 0 &&
			end + 1 < catalog.length &&
			scroll + host.clientHeight >= host.scrollHeight - scrollTail - threshold
		) {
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
			resetProgress();
			cancelAnimationFrame(compositionFrame);
			layout?.destroy();
			trial?.destroy();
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

{#if showProgress}
	{#if pending}<p role="status">{loadingLabel[pending.kind]}</p>{/if}
	{#if pending && progress && progress.total > 0}
		<p>
			<progress aria-label="Chapter bodies loaded" value={progress.loaded} max={progress.total}
			></progress>
			<span aria-hidden="true">{progress.loaded} of {progress.total} chapters loaded</span>
		</p>
	{:else if readingBody}
		<p role={pending ? undefined : 'status'}>Waiting for the current chapter read to finish.</p>
	{/if}
{/if}
{#if pending}
	<button type="button" onmousedown={(event) => event.preventDefault()} onclick={cancel}
		>Cancel loading</button
	>
{/if}
{#if message}<p role="alert">{message}</p>{/if}
{#if !view && !pending && openingIndex >= 0}
	<button
		type="button"
		disabled={pumping || navigationDisabled}
		onclick={() => request({ kind: 'jump', index: openingIndex })}>Retry chapter load</button
	>
{/if}
{#if !fill && paginated && view}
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
{#if paginationTrial}
	<p role="status" data-pagination-trial={trialStatus}>
		{#if trialStatus === 'pending'}
			Pagination trial: measuring loaded chapters…
		{:else if trialStatus === 'failed'}
			Pagination trial: layout failed. You can still edit and save.
		{:else}
			Pagination trial: layout ready.
		{/if}
	</p>
	<div class="pagination-stage" bind:this={stageMount} inert aria-hidden="true"></div>
{/if}
<div
	class="viewport"
	class:paginationTrial
	class:wide
	class:desktop={!diagnostics && !fill}
	class:fill
	bind:this={host}
	onwheel={loadNearEdge}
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
	.viewport::after {
		content: '';
		display: block;
		block-size: var(--chapter-scroll-tail, 0px);
	}
	.viewport.desktop {
		height: clamp(16rem, 55vh, 40rem);
		max-width: 100%;
		border: 1px solid currentColor;
	}

	.viewport.fill {
		min-height: 0;
		min-width: 0;
		flex: 1;
		height: auto;
		width: auto;
		background: hsl(var(--background));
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
	.viewport.fill :global(.ProseMirror) {
		min-height: 100%;
		padding: 1rem;
		font: inherit;
		line-height: 1.65;
		outline: none;
	}
	.paginationTrial :global(.ProseMirror) {
		box-sizing: content-box;
		width: 38rem;
		margin-inline: auto;
		overflow-wrap: anywhere;
	}
	.pagination-stage {
		position: fixed;
		inset: 0 auto auto 0;
		width: 40rem;
		height: 0;
		overflow: hidden;
		visibility: hidden;
		line-height: 1.65;
		overflow-wrap: anywhere;
		--editor-width: 38rem;
		--editor-height: 48rem;
		--editor-x-padding: 1rem;
		--editor-y-padding: 1rem;
	}
	.pagination-stage :global(.prosemirror-page) {
		box-sizing: content-box;
		border: 0;
		display: flow-root;
	}
	.pagination-stage :global([data-chapter-boundary]),
	.viewport :global([data-chapter-boundary]) {
		border-block-start: 1px dashed;
	}
	output {
		display: block;
	}
</style>
