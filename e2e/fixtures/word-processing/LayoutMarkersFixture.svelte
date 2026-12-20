<script lang="ts">
	import { onDestroy } from 'svelte';
	import type { Node } from 'prosemirror-model';
	import { baseKeymap, toggleMark } from 'prosemirror-commands';
	import { history, redo, redoDepth, undo, undoDepth } from 'prosemirror-history';
	import { keymap } from 'prosemirror-keymap';
	import { EditorState, TextSelection, type Transaction } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import { PageLayoutManager } from '$lib/editor/state/page-layout.svelte';
	import { decodeMarkedContent, encodeMarkedContent, markerSchema } from './layout-marker-model';
	import {
		enterMarkedBlock,
		insertLayoutFiller,
		layoutMarkerUndoRepair,
		promoteEditedFiller,
		reuniteMarkedBoundary,
		splitMarkedBlock,
	} from './layout-marker-transactions';

	const layout = new PageLayoutManager();
	const { nodes, marks } = markerSchema;
	const plugins = [
		history(),
		layoutMarkerUndoRepair(),
		keymap({
			Enter: enterMarkedBlock,
			'Mod-z': undo,
			'Mod-Shift-z': redo,
			'Mod-b': toggleMark(marks.bold),
		}),
		keymap(baseKeymap),
	];
	let target: HTMLElement;
	let view: EditorView | undefined;
	let nextToken = 0;
	let summary = $state('');
	let baseline = '';
	let bootstrap = false;

	function makeDoc(blocks: Node[]): Node {
		const page = nodes.page.createChecked({ index: 0 }, blocks);
		return nodes.doc.createChecked(null, page);
	}

	function sample(): Node {
		const longText = markerSchema.text(
			'The harbor is quiet before the first ferry. '.repeat(36).trimEnd(),
			[marks.bold.create()],
		);
		const title = nodes.heading.createChecked({ level: 2 }, longText);
		const separateTitle = nodes.heading.createChecked(
			{ level: 2 },
			markerSchema.text('The next heading'),
		);
		const paragraph = nodes.paragraph.createChecked({ indent: 2, align: 'center' }, longText);
		const short = nodes.paragraph.createChecked(
			null,
			markerSchema.text('After the authored break.'),
		);
		return makeDoc([title, separateTitle, paragraph, nodes.pageEnd.createChecked(), short]);
	}

	function install(doc: Node, width = 340): EditorView {
		view?.destroy();
		setWidth(width);
		nextToken = 0;
		baseline = encodeMarkedContent(doc);
		bootstrap = false;
		const state = EditorState.create({ doc, plugins });
		const editor = new EditorView(target, {
			state,
			dispatchTransaction(transaction: Transaction) {
				const current = editor.state;
				const edited = promoteEditedFiller(current, transaction);
				editor.updateState(current.apply(edited));
				inspect(editor);
			},
		});
		view = editor;
		return editor;
	}

	function inspect(editor: EditorView): void {
		const { state } = editor;
		const { doc } = state;
		const fragments: { heading: number; paragraph: number; filler: number } = {
			heading: 0,
			paragraph: 0,
			filler: 0,
		};
		doc.descendants((node) => {
			if (node.attrs.layoutIn !== null && node.attrs.layoutIn !== undefined) {
				if (node.type === nodes.heading) {
					fragments.heading++;
				} else if (node.type === nodes.paragraph) {
					fragments.paragraph++;
				}
			}
			if (node.attrs.layoutFiller === true) {
				fragments.filler++;
			}
		});
		let authored: string | null = null;
		let error: string | null = null;
		try {
			authored = encodeMarkedContent(doc);
		} catch (cause) {
			error = String(cause);
		}
		const overflowing = Array.from(editor.dom.children).filter(pageOverflows).length;
		summary = JSON.stringify({
			authored,
			baseline,
			bootstrap,
			error,
			fragments,
			overflowing,
			pages: doc.childCount,
			width: editor.dom.firstElementChild?.getBoundingClientRect().width,
			caret: {
				text: state.selection.$head.parent.textContent,
				offset: state.selection.$head.parentOffset,
			},
			undo: undoDepth(state),
			redo: redoDepth(state),
		});
	}

	function pageOverflows(page: Element): boolean {
		if (!(page instanceof HTMLElement)) {
			throw new Error('Expected an HTML page');
		}
		const bottom = layout.calculatePageBottom(page);
		return Array.from(page.children).some(
			(block) => block.getBoundingClientRect().bottom > bottom + 0.5,
		);
	}

	function splitPage(state: EditorState, pos: number): Transaction {
		return state.tr.split(pos).setStoredMarks(state.storedMarks).setMeta('addToHistory', false);
	}

	// Reuse the real DOM measurements, but build only the fixture's forward transactions.
	function nextPage(editor: EditorView, index: number): Transaction | null {
		const page = layout.getPage(editor, index);
		if (!page) {
			throw new Error('Missing experimental page');
		}
		const { state } = editor;
		const bottom = layout.calculatePageBottom(page.pageEl);
		const details = layout.getPageOverflowInformation(editor, bottom, page);
		const start = page.pageOffset + 1;
		if (layout.pageIsOverflowing(details)) {
			const { overflowingNode, overflowingNodeOffset, overflowingEl } = details;
			if (overflowingNode.type !== nodes.heading && overflowingNode.type !== nodes.paragraph) {
				throw new Error(`No marked split for ${overflowingNode.type.name}`);
			}
			const { splitOffset } = layout.getSplitOffsetForOverflowingElement(
				bottom,
				overflowingNode,
				overflowingEl,
			);
			const pos = start + overflowingNodeOffset + splitOffset;
			if (state.doc.resolve(pos).depth === 2) {
				nextToken++;
				return splitMarkedBlock(state, pos, `measured-${nextToken}`);
			}
			if (pos > start) {
				return splitPage(state, pos);
			}
			const tr = insertLayoutFiller(state, pos);
			const afterFiller = tr.mapping.map(pos, 1);
			tr.split(afterFiller);
			return tr.setStoredMarks(state.storedMarks);
		}
		if (details.hasDiscoveredPageEnd && details.lastNodeOffset + 1 < page.pageNode.content.size) {
			return splitPage(state, start + details.lastNodeOffset + 1);
		}
		return null;
	}

	function paginate(editor: EditorView): void {
		for (let index = 0; index < editor.state.doc.childCount; index++) {
			if (index >= 24) {
				throw new Error('Layout marker fixture exceeded the page limit');
			}
			const transaction = nextPage(editor, index);
			if (transaction) {
				editor.dispatch(transaction);
			}
		}
		inspect(editor);
	}

	function runMeasured(): void {
		paginate(install(sample()));
	}

	function reopen(): void {
		if (!view) {
			return;
		}
		const doc = decodeMarkedContent(encodeMarkedContent(view.state.doc));
		const editor = install(doc);
		bootstrap = doc.childCount === 1;
		paginate(editor);
	}

	function runEditing(filler: boolean, preceding = 'Head tail', width = 340): void {
		const text = markerSchema.text(preceding);
		const paragraph = nodes.paragraph.createChecked({ indent: 2 }, text);
		const blank = nodes.paragraph.createChecked();
		const editor = install(makeDoc([blank, paragraph]), width);
		const splitPos = 1 + blank.nodeSize + 1 + 5;
		editor.dispatch(splitMarkedBlock(editor.state, splitPos, 'initial-pair'));
		if (filler) {
			editor.dispatch(reuniteMarkedBoundary(editor.state, 1));
		}
		const { state } = editor;
		const rightStart = state.doc.child(0).nodeSize + 2;
		const caret = TextSelection.create(state.doc, rightStart);
		editor.dispatch(state.tr.setSelection(caret));
		editor.focus();
	}

	function setWidth(width: number): void {
		target.style.setProperty('--fixture-page-width', `${width}px`);
	}

	function startWidthTrial(): void {
		const preceding = 'The harbor is quiet before the first ferry. '.repeat(9).trimEnd();
		runEditing(true, preceding, 560);
	}

	function reflowNarrower(): void {
		if (!view) {
			return;
		}
		setWidth(225);
		paginate(view);
		view.focus();
	}

	function reflowOtherBlock(): void {
		if (!view) {
			return;
		}
		const { state } = view;
		const page = state.doc.firstChild;
		if (page?.childCount !== 2) {
			throw new Error('Expected the fixture blank followed by the reunited head');
		}
		const blank = page.child(0);
		const head = page.child(1);
		// Reflow the head without moving the edit into another undo group.
		const pos = 2 + blank.nodeSize + Math.floor(head.content.size / 2);
		view.dispatch(splitMarkedBlock(state, pos, 'reflow-after-edit'));
		view.focus();
	}

	function splitEditedFiller(): void {
		if (!view) {
			return;
		}
		const { state } = view;
		const caret = state.selection.$head;
		const paragraph = caret.parent;
		if (
			caret.depth !== 2 ||
			paragraph.type !== nodes.paragraph ||
			paragraph.content.size < 2 ||
			paragraph.attrs.layoutOut !== null
		) {
			return;
		}
		const pos = caret.start() + Math.floor(paragraph.content.size / 2);
		nextToken++;
		view.dispatch(splitMarkedBlock(state, pos, `edited-block-${nextToken}`));
		view.focus();
	}

	function breakPair(): void {
		runEditing(false);
		if (!view) {
			throw new Error('Missing continuation view');
		}
		const { state } = view;
		const misplaced = state.doc.child(0).nodeSize + 1;
		const lookalike = nodes.paragraph.createChecked(
			{ indent: 2 },
			markerSchema.text('Unrelated paragraph'),
		);
		view.dispatch(state.tr.insert(misplaced, lookalike));
	}

	onDestroy(() => view?.destroy());
</script>

<h1>Layout marker experiment</h1>
<button onclick={runMeasured}>Measure marked breaks</button>
<button onclick={reopen}>Reopen authored chapter</button>
<button onclick={() => runEditing(true)}>Edit reunion filler</button>
<button onclick={() => runEditing(false)}>Edit continuation</button>
<button onclick={reflowOtherBlock}>Reflow other block</button>
<button onclick={splitEditedFiller}>Split the edited paragraph</button>
<button onclick={startWidthTrial}>Start width trial</button>
<button onclick={reflowNarrower}>Reflow at a narrower width</button>
<button onclick={breakPair}>Displace an endpoint</button>
<details>
	<summary>Inspect authored snapshot</summary>
	<output data-testid="layout-markers-result">{summary}</output>
</details>
<section aria-label="Layout marker editor" bind:this={target}></section>

<style>
	output {
		overflow-wrap: anywhere;
	}
	section :global(.ProseMirror) {
		font: 16px / 20px monospace;
		white-space: pre-wrap;
	}
	section :global(.prosemirror-page) {
		box-sizing: border-box;
		width: var(--fixture-page-width, 340px);
		height: 256px;
		padding: 12px;
		border: 1px solid;
		margin-bottom: 12px;
	}
	section :global(.prosemirror-page > p),
	section :global(.prosemirror-page > h2) {
		margin: 0;
	}
</style>
