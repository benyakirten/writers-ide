<script lang="ts">
	import { onMount } from 'svelte';
	import { redoDepth, undoDepth } from 'prosemirror-history';
	import { Fragment, type Node } from 'prosemirror-model';
	import { Selection, TextSelection } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import 'prosemirror-view/style/prosemirror.css';
	import { decodeChapter } from '../../../src/lib/editor/local-project/document';
	import {
		applyManuscriptTransaction,
		copyAuthoredSlice,
		createManuscriptEditor,
		readManuscriptSnapshot,
	} from '../../../src/lib/editor/local-project/manuscript-merge';
	import { nearbyManuscriptLayout, type LayoutReport } from './nearby-manuscript-layout';

	const { paginated = false }: { paginated?: boolean } = $props();

	type Intent =
		| { kind: 'jump' | 'neighbor'; index: number }
		| { kind: 'range'; index: number; anchor: number };
	const catalog = Array.from({ length: 18 }, (_, i) => ({
		id: String(i + 1),
		title: `Chapter ${i + 1}`,
	}));
	const startingIndex = 1;
	const cache = new Map<number, Node>();
	let host: HTMLDivElement;
	let view: EditorView | undefined;
	let start = startingIndex;
	let end = startingIndex;
	let pending = $state.raw<Intent>();
	let pumping = false;
	let alive = true;
	let holdNext = $state(false);
	let held = $state(false);
	let releaseRead: ((success: boolean) => void) | undefined;
	let reads = $state<number[]>([]);
	let message = $state('');
	let report = $state('');
	let saved = $state('');
	let layout: ReturnType<typeof nearbyManuscriptLayout> | undefined;
	let layoutReport = $state.raw<LayoutReport>();
	let wide = $state(false);

	async function read(index: number): Promise<Node> {
		const existing = cache.get(index);
		if (existing) {
			return existing;
		}
		reads = [...reads, index + 1];
		if (holdNext) {
			holdNext = false;
			held = true;
			const success = await new Promise<boolean>((resolve) => (releaseRead = resolve));
			held = false;
			releaseRead = undefined;
			if (!success) {
				throw new Error('Chapter read failed.');
			}
		}
		const text = `Text of chapter ${index + 1}. `;
		const content = [
			{
				type: 'paragraph',
				content: [{ type: 'text', text: text.repeat(paginated ? 22 : 12).trimEnd() }],
			},
		];
		const body = decodeChapter(JSON.stringify({ type: 'doc', content }));
		return body;
	}

	function snapshot() {
		if (!view) {
			return;
		}
		const { chapters, bodies } = readManuscriptSnapshot(view.state.doc, catalog[start]);
		const outline = [...catalog.slice(0, start), ...chapters, ...catalog.slice(end + 1)];
		const edits = Array.from(bodies, ([id, doc]) => ({ id, doc }));
		const changed = edits.filter(({ id, doc }) => !doc.eq(loadedBody(Number(id) - 1)));
		const liveIds = new Set(chapters.map(({ id }) => id));
		const retired = catalog.slice(start, end + 1).filter(({ id }) => !liveIds.has(id));
		return {
			outline: outline.map(({ id }) => id),
			edits: changed.map(({ id, doc }) => ({ id, document: doc.toJSON() })),
			retired: retired.map(({ id }) => id),
		};
	}

	function publish(): void {
		if (!view) {
			return;
		}
		const { doc, selection } = view.state;
		report = JSON.stringify({
			window: [start + 1, end + 1],
			anchor: selection.anchor,
			head: selection.head,
			selected: doc.textBetween(selection.from, selection.to, '\n'),
			undo: undoDepth(view.state),
			capture: snapshot(),
		});
	}

	function chapterStart(index: number): number | undefined {
		if (index === start) {
			return 1;
		}
		let target: number | undefined;
		view?.state.doc.forEach((node, offset) => {
			if (node.type.name === 'chapterBoundary' && node.attrs.nextId === catalog[index].id) {
				target = offset + node.nodeSize + 1;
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
		start = first;
		end = last;
		editor.updateState(editor.state.apply(tr));
		layout?.sync();
		if (intent.kind === 'range') {
			const head = chapterStart(intent.index);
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
						layout?.sync();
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
				layout = nearbyManuscriptLayout(view, host, (report) => (layoutReport = report));
			}
		}
		publish();
	}

	function blockPendingInput(_view: EditorView, event: Event): boolean {
		if (pending?.kind !== 'range') {
			return false;
		}
		event.preventDefault();
		return true;
	}

	function handleKey(editor: EditorView, event: KeyboardEvent): boolean {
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
		message = '';
		pending = intent;
		void pump();
	}

	async function pump(): Promise<void> {
		if (pumping) {
			return;
		}
		pumping = true;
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
		}
	}

	async function loadIntent(intent: Intent): Promise<void> {
		const first = intent.kind === 'range' ? Math.min(start, intent.index) : intent.index;
		const last = intent.kind === 'range' ? Math.max(end, intent.index) : intent.index;
		for (let index = first; index <= last; index++) {
			if (!cache.has(index)) {
				const body = await read(index);
				if (!alive || pending !== intent) {
					return;
				}
				cache.set(index, body);
			}
		}
		if (intent.kind === 'jump') {
			open(intent.index);
		} else {
			extendWindow(intent);
		}
		cancel();
	}

	function choose(index: number, event: MouseEvent): void {
		const editor = view;
		if (!editor || editor.composing) {
			return;
		}
		if (event.shiftKey) {
			if (index >= start && index <= end && chapterStart(index) === undefined) {
				return;
			}
			request({ kind: 'range', index, anchor: editor.state.selection.anchor });
			return;
		}
		cancel();
		if (index >= start && index <= end) {
			const head = chapterStart(index);
			if (head !== undefined) {
				editor.dispatch(
					editor.state.tr
						.setSelection(TextSelection.create(editor.state.doc, head))
						.scrollIntoView(),
				);
				editor.focus();
			}
			return;
		}
		const capture = snapshot();
		if (
			capture &&
			(capture.edits.length ||
				capture.retired.length ||
				undoDepth(editor.state) ||
				redoDepth(editor.state))
		) {
			message = 'This trial only jumps to a distant chapter from a clean editor.';
			return;
		}
		request({ kind: 'jump', index });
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
		request({ kind: 'jump', index: startingIndex });
		return () => {
			alive = false;
			cancel();
			releaseRead?.(false);
			layout?.destroy();
			view?.destroy();
		};
	});
</script>

<h1>Incremental manuscript trial</h1>
<nav aria-label="Chapter destinations">
	{#each catalog as chapter, index (chapter.id)}
		<button
			type="button"
			onmousedown={(event) => event.preventDefault()}
			onclick={(event) => choose(index, event)}>{chapter.title}</button
		>
	{/each}
</nav>
<label><input type="checkbox" bind:checked={holdNext} /> Hold next read</label>
{#if held}
	<button type="button" onclick={() => releaseRead?.(true)}>Release read</button>
	<button type="button" onclick={() => releaseRead?.(false)}>Fail read</button>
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
		onclick={() => (wide = !wide)}>{wide ? 'Use narrow pages' : 'Use wide pages'}</button
	>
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
<div class="viewport" class:wide bind:this={host} onwheel={loadNearEnd}></div>
<button type="button" onclick={() => (saved = JSON.stringify(snapshot()))}>Capture Save</button>
<output data-testid="reads">{JSON.stringify(reads)}</output>
<output data-testid="report">{report}</output>
<output data-testid="capture">{saved}</output>

<style>
	.viewport {
		height: 12rem;
		width: 27rem;
		overflow: auto;
		overflow-anchor: none;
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
