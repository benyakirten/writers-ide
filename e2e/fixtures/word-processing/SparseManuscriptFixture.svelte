<script lang="ts">
	import { onMount } from 'svelte';
	import { isHistoryTransaction, redo, redoDepth, undo, undoDepth } from 'prosemirror-history';
	import { Fragment, type Node } from 'prosemirror-model';
	import { TextSelection, type EditorState, type Transaction } from 'prosemirror-state';
	import { Decoration, DecorationSet, EditorView } from 'prosemirror-view';
	import 'prosemirror-view/style/prosemirror.css';
	import { decodeChapter } from '../../../src/lib/editor/local-project/document';
	import {
		applyManuscriptTransaction,
		copyAuthoredSlice,
		createManuscriptEditor,
	} from '../../../src/lib/editor/local-project/manuscript-merge';

	type Strategy = 'contiguous' | 'windowed';
	type ChapterSpan = { number: number; marker: number; start?: number; end?: number };
	type Report = { loaded: number[]; current: number; selected: string; undo: number; redo: number };

	const { strategy }: { strategy: Strategy } = $props();
	const chapterCount = 64;
	const catalog = Array.from({ length: chapterCount }, (_, index) => ({
		id: String(index + 1),
		title: `Chapter ${index + 1}`,
	}));
	const spansByDoc = new WeakMap<Node, ChapterSpan[]>();
	let host: HTMLDivElement;
	let view: EditorView | undefined;
	let alive = true;
	let pending = $state(false);
	let error = $state('');
	let report = $state.raw<Report>();

	function chapterSpans(doc: Node): ChapterSpan[] {
		const cached = spansByDoc.get(doc);
		if (cached) {
			return cached;
		}
		const spans: ChapterSpan[] = [];
		let chapter: ChapterSpan | undefined;
		doc.forEach((node, offset) => {
			if (node.type.name === 'chapterBoundary') {
				chapter = { number: Number(node.attrs.nextId), marker: offset };
				spans.push(chapter);
			} else if (chapter && node.isTextblock) {
				chapter.start ??= offset + 1;
				chapter.end = offset + 1 + node.content.size;
			}
		});
		spansByDoc.set(doc, spans);
		return spans;
	}

	function chapterAt(spans: ChapterSpan[], position: number): number {
		return spans.findLast(({ marker }) => marker <= position)!.number;
	}

	function publish(state: EditorState): void {
		const { doc, selection } = state;
		const spans = chapterSpans(doc);
		report = {
			loaded: spans.map(({ number }) => number),
			current: chapterAt(spans, selection.head),
			selected: doc.textBetween(selection.from, selection.to, '\n'),
			undo: undoDepth(state),
			redo: redoDepth(state),
		};
	}

	function gapDecorations(state: EditorState): DecorationSet {
		const spans = chapterSpans(state.doc);
		const widgets: Decoration[] = [];
		for (let index = 1; index < spans.length; index++) {
			const first = spans[index - 1].number + 1;
			const last = spans[index].number - 1;
			if (first <= last) {
				const label =
					first === last ? `Unread chapter ${first}` : `Unread chapters ${first}–${last}`;
				widgets.push(Decoration.widget(spans[index].marker, () => makeGap(label), { key: label }));
			}
		}
		return DecorationSet.create(state.doc, widgets);
	}

	function makeGap(label: string): HTMLElement {
		const gap = document.createElement('div');
		gap.className = 'sparse-gap';
		gap.textContent = label;
		return gap;
	}

	async function stageBodies(numbers: number[]): Promise<Map<string, Node>> {
		const browser = window as typeof window & {
			readSparseManuscriptChapter?(number: number): Promise<string>;
		};
		const bodies = new Map<string, Node>();
		for (const number of numbers) {
			try {
				if (!browser.readSparseManuscriptChapter) {
					throw new Error('The benchmark did not install its chapter reader.');
				}
				const serialized = await browser.readSparseManuscriptChapter(number);
				if (!alive) {
					break;
				}
				bodies.set(String(number), decodeChapter(serialized));
			} catch (cause) {
				const detail = cause instanceof Error ? cause.message : String(cause);
				throw new Error(`Could not load Chapter ${number}: ${detail}`);
			}
		}
		return bodies;
	}

	function missingChapters(spans: ChapterSpan[], source: number, target: number, extend: boolean) {
		const loaded = new Set(spans.map(({ number }) => number));
		if (!extend && loaded.has(target)) {
			return [];
		}
		const windowed = !extend && strategy === 'windowed';
		const first = windowed ? Math.max(1, target - 1) : Math.min(source, target);
		const last = windowed ? Math.min(chapterCount, target + 1) : Math.max(source, target);
		const missing: number[] = [];
		// Keep one neighbor of the opening chapter as well as the destination window.
		if (windowed && loaded.size === 1 && loaded.has(1) && first > 2) {
			missing.push(2);
		}
		for (let number = first; number <= last; number++) {
			if (!loaded.has(number)) {
				missing.push(number);
			}
		}
		return missing;
	}

	function insertBodies(state: EditorState, bodies: Map<string, Node>): Transaction {
		const tr = state.tr.setMeta('addToHistory', false);
		const spans = chapterSpans(state.doc);
		const { schema } = state;
		const runs = new Map<number, Node[]>();
		let index = 0;
		for (const [id, body] of bodies) {
			while (index < spans.length && spans[index].number < Number(id)) {
				index++;
			}
			const position = spans[index]?.marker ?? state.doc.content.size;
			const blocks = runs.get(position) ?? [];
			const { title } = catalog[Number(id) - 1];
			blocks.push(schema.nodes.chapterBoundary.create({ nextId: id, title }));
			body.forEach((node) => blocks.push(schema.nodeFromJSON(node.toJSON())));
			runs.set(position, blocks);
		}
		// Group adjacent insertions without replacing existing text or its history mappings.
		for (const [position, blocks] of runs) {
			tr.insert(tr.mapping.map(position), Fragment.fromArray(blocks));
		}
		return tr;
	}

	async function navigate(target: number, extend: boolean): Promise<void> {
		const editor = view;
		if (!editor || pending || editor.composing) {
			return;
		}
		const { doc, selection } = editor.state;
		if (extend && !(selection instanceof TextSelection)) {
			error = 'Place the caret in chapter text before extending the selection.';
			return;
		}
		const spans = chapterSpans(doc);
		const source = chapterAt(spans, extend ? selection.anchor : selection.head);
		const numbers = missingChapters(spans, source, target, extend);
		pending = true;
		error = '';
		try {
			const bodies = await stageBodies(numbers);
			if (!alive) {
				return;
			}
			const tr = insertBodies(editor.state, bodies);
			const destination = chapterSpans(tr.doc).find(({ number }) => number === target);
			const head = extend ? destination?.end : destination?.start;
			if (head === undefined) {
				throw new Error(`Chapter ${target} has no text position.`);
			}
			const anchor = extend ? tr.mapping.map(selection.anchor) : head;
			tr.setSelection(TextSelection.create(tr.doc, anchor, head)).scrollIntoView();
			commit(editor, tr);
			editor.focus();
		} catch (cause) {
			error = cause instanceof Error ? cause.message : String(cause);
		} finally {
			pending = false;
		}
	}

	function spansSelection(state: EditorState, gapsOnly = false): boolean {
		const { doc, selection } = state;
		const spans = chapterSpans(doc);
		const from = chapterAt(spans, selection.from);
		const to = chapterAt(spans, selection.to);
		if (!gapsOnly) {
			return from !== to;
		}
		const inside = spans.filter(({ number }) => number >= from && number <= to);
		return inside.length !== to - from + 1;
	}

	function blockEvent(event: Event, blocked: boolean): boolean {
		if (blocked) {
			event.preventDefault();
		}
		return blocked;
	}

	function commit(editor: EditorView, tr: Transaction): void {
		const next = applyManuscriptTransaction(editor.state, tr);
		editor.updateState(next);
		publish(next);
	}

	function dispatchEdit(this: EditorView, tr: Transaction): void {
		if (tr.docChanged) {
			const before = chapterSpans(this.state.doc);
			const after = chapterSpans(tr.doc);
			const changesOutline =
				before.length !== after.length ||
				before.some(({ number }, index) => number !== after[index].number);
			// The benchmark keeps chapter identities fixed. This also rejects edge deletes that
			// try to merge the two mounted chapters on either side of an unread range.
			if (pending || changesOutline || (!isHistoryTransaction(tr) && spansSelection(this.state))) {
				this.updateState(this.state);
				return;
			}
		}
		commit(this, tr);
	}

	// The packaged runner drives only fixture edits. It measures navigation, not native typing.
	export function editBenchmarkParagraph(number: number, text: string): void {
		const editor = view;
		if (!editor || pending) {
			throw new Error('The benchmark editor is not ready.');
		}
		const { doc, selection } = editor.state;
		const spans = chapterSpans(doc);
		if (chapterAt(spans, selection.head) !== number) {
			throw new Error(`Chapter ${number} is not selected.`);
		}
		const span = spans.find((chapter) => chapter.number === number)!;
		let position: number | undefined;
		doc.nodesBetween(span.start!, span.end!, (node, offset) => {
			if (position === undefined && node.type.name === 'paragraph') {
				position = offset + 1;
			}
		});
		if (position === undefined) {
			throw new Error(`Chapter ${number} does not have a benchmark paragraph.`);
		}
		editor.dispatch(editor.state.tr.insertText(text, position, position));
	}

	export function replayBenchmarkEdit(direction: 'undo' | 'redo'): boolean {
		const editor = view;
		return (
			!!editor && !pending && (direction === 'undo' ? undo : redo)(editor.state, editor.dispatch)
		);
	}

	async function open(): Promise<void> {
		pending = true;
		error = '';
		try {
			const bodies = await stageBodies([1]);
			if (!alive) {
				return;
			}
			const { state } = createManuscriptEditor([catalog[0]], bodies, true);
			view = new EditorView(host, {
				state,
				attributes: {
					role: 'textbox',
					'aria-label': 'Sparse manuscript',
					'aria-multiline': 'true',
				},
				decorations: gapDecorations,
				transformCopied: copyAuthoredSlice,
				dispatchTransaction: dispatchEdit,
				handleDOMEvents: {
					beforeinput(editor, event) {
						const history = event.inputType === 'historyUndo' || event.inputType === 'historyRedo';
						return blockEvent(event, pending || (!history && spansSelection(editor.state)));
					},
					copy: (editor, event) => blockEvent(event, pending || spansSelection(editor.state, true)),
					cut: (editor, event) => blockEvent(event, pending || spansSelection(editor.state)),
					paste: (editor, event) => blockEvent(event, pending || spansSelection(editor.state)),
					drop: (_editor, event) => blockEvent(event, true),
				},
			});
			publish(state);
		} catch (cause) {
			error = cause instanceof Error ? cause.message : String(cause);
		} finally {
			pending = false;
		}
	}

	onMount(() => {
		void open();
		return () => {
			alive = false;
			view?.destroy();
		};
	});
</script>

<p>
	Shift-click an outline button to select through unread chapters. Mouse and arrow selections do not
	load text. Edit within a single chapter.
</p>
{#if error}
	<p role="alert">{error}</p>
	{#if !report}
		<button type="button" onclick={open}>Retry chapter load</button>
	{/if}
{/if}
<div class="workspace">
	<nav aria-label="Chapter destinations">
		{#each catalog as chapter, index (chapter.id)}
			<button
				type="button"
				disabled={pending || !report}
				aria-current={report?.current === index + 1 ? 'true' : undefined}
				onmousedown={(event) => event.preventDefault()}
				onclick={(event) => navigate(index + 1, event.shiftKey)}>{chapter.title}</button
			>
		{/each}
	</nav>
	<div class="editor" bind:this={host}></div>
</div>
{#if report}
	<output hidden data-testid="sparse-manuscript-report">{JSON.stringify(report)}</output>
{/if}

<style>
	.workspace {
		display: grid;
		grid-template-columns: 10rem minmax(0, 1fr);
		height: min(80vh, 48rem);
		gap: 1rem;
	}

	nav,
	.editor {
		overflow: auto;
	}

	nav button {
		display: block;
		width: 100%;
		min-height: 1.75rem;
	}

	nav button[aria-current] {
		font-weight: bold;
	}

	.editor :global(.ProseMirror) {
		padding: 0 1rem;
	}

	.editor :global(.sparse-gap) {
		padding: 0.5rem;
		border-block: 1px dashed;
		user-select: none;
	}
</style>
