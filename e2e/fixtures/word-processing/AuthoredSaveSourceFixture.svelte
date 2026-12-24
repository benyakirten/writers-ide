<script lang="ts">
	import { onDestroy } from 'svelte';
	import { history, redo, redoDepth, undo, undoDepth } from 'prosemirror-history';
	import type { Node, Slice } from 'prosemirror-model';
	import { EditorState, TextSelection } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import {
		AuthoredProjectHistory,
		projectSelectionToLayout,
		type AuthoredSelection,
	} from './authored-project-history';
	import {
		pasteChapter,
		pasteHtml,
		samplePaste,
		sampleReplacementRange,
	} from './authored-save-source-sample';
	import { decodeMarkedContent, encodeMarkedContent } from './layout-marker-model';
	import { layoutMarkerUndoRepair, promoteEditedFiller } from './layout-marker-transactions';
	import { countOverflowingPages, paginateMarkedView } from './measured-marker-layout';

	type Candidate = 'marked' | 'authored';
	type Phase =
		| 'selected'
		| 'selection-refused'
		| 'edited'
		| 'narrowed'
		| 'undone'
		| 'redone'
		| 'reopened'
		| 'reopen-refused';
	const pasteTrial = new URLSearchParams(window.location.search).get('input') === 'paste';
	const original = decodeMarkedContent(pasteChapter);
	const range = sampleReplacementRange(original);
	const reference = EditorState.create({ doc: original, selection: range });
	const selectedReferenceText = original.textBetween(range.from, range.to, '', '');
	const before = encodeMarkedContent(original);
	const expectedPaste = samplePaste();
	const referenceEdit = pasteTrial
		? reference.tr.replaceSelection(expectedPaste)
		: reference.tr.insertText('x');
	const after = encodeMarkedContent(referenceEdit.doc);
	let host: HTMLElement;
	let view: EditorView | undefined;
	let project: AuthoredProjectHistory | undefined;
	let candidate: Candidate;
	let phase: Phase;
	let token = 0;
	let armed = false;
	let editError: string | null = null;
	let refusedSelection: { browser: AuthoredSelection | null } | undefined;
	let selectionStatus = $state('');
	let inputSelection: { model: AuthoredSelection; browser: AuthoredSelection | null } | null = null;
	let pastedSlice: unknown = null;
	let layoutError: string | null = null;
	let layoutTransactions = 0;
	let summary = $state('');

	function readSnapshot(editor: EditorView, source = project?.current.doc ?? editor.state.doc) {
		try {
			return { content: encodeMarkedContent(source), error: null };
		} catch (cause) {
			return { content: null, error: String(cause) };
		}
	}

	function inspect(editor: EditorView): void {
		const { doc, selection } = editor.state;
		summary = JSON.stringify({
			candidate,
			input: pasteTrial ? 'paste' : 'text',
			phase,
			before,
			after,
			editError,
			inputSelection,
			pastedSlice,
			layoutError,
			layoutTransactions,
			snapshot: readSnapshot(editor),
			displayed: readSnapshot(editor, doc),
			visibleText: doc.textContent,
			width: editor.dom.firstElementChild?.getBoundingClientRect().width,
			pages: doc.childCount,
			overflowing: countOverflowingPages(editor),
			undo: project?.undoDepth ?? undoDepth(editor.state),
			redo: project?.redoDepth ?? redoDepth(editor.state),
			selectedPages: [selection.$anchor.index(0), selection.$head.index(0)],
			selectedReferenceText,
			selectedText: doc.textBetween(selection.from, selection.to, '', ''),
			selectionReversed: selection.anchor > selection.head,
		});
	}

	function layout(editor: EditorView): void {
		layoutError = null;
		layoutTransactions = 0;
		try {
			const work = paginateMarkedView(editor, () => {
				token++;
				return `save-source-${token}`;
			});
			layoutTransactions = work.layoutTransactions;
		} catch (cause) {
			layoutError = String(cause);
		}
	}

	function setWidth(width: number): void {
		host.style.setProperty('--fixture-page-width', `${width}px`);
	}

	function install(doc: Node): EditorView {
		view?.destroy();
		const plugins = candidate === 'marked' ? [history(), layoutMarkerUndoRepair()] : [];
		const editor = new EditorView(host, {
			state: EditorState.create({ doc, plugins }),
			editable: () => armed,
			handleTextInput: acceptReplacement,
			handlePaste(editor, _event, slice) {
				return acceptPaste(editor, slice);
			},
			dispatchTransaction(transaction) {
				const applied = promoteEditedFiller(editor.state, transaction);
				editor.updateState(editor.state.apply(applied));
			},
		});
		view = editor;
		return editor;
	}

	function projectAuthored(editor: EditorView, history: AuthoredProjectHistory): void {
		const { doc, selection } = history.current;
		editor.updateState(EditorState.create({ doc }));
		layout(editor);
		const projected = projectSelectionToLayout(editor.state.doc, doc, selection);
		const cursor = TextSelection.create(editor.state.doc, projected.anchor, projected.head);
		editor.dispatch(editor.state.tr.setSelection(cursor).setMeta('addToHistory', false));
	}

	function finishInput(editor: EditorView, applyEdit: () => void): boolean {
		armed = false;
		editor.setProps({ editable: () => armed });
		phase = 'edited';
		try {
			applyEdit();
			if (project) {
				projectAuthored(editor, project);
			} else {
				layout(editor);
			}
		} catch (cause) {
			editError = String(cause);
		}
		inspect(editor);
		return true;
	}

	function readBrowserSelection(editor: EditorView): AuthoredSelection | null {
		const selection = editor.dom.ownerDocument.getSelection();
		const anchorNode = selection?.anchorNode;
		const focusNode = selection?.focusNode;
		if (
			!selection ||
			selection.rangeCount !== 1 ||
			!anchorNode ||
			!focusNode ||
			!editor.dom.contains(anchorNode) ||
			!editor.dom.contains(focusNode)
		) {
			return null;
		}
		try {
			return {
				anchor: editor.posAtDOM(anchorNode, selection.anchorOffset),
				head: editor.posAtDOM(focusNode, selection.focusOffset),
			};
		} catch {
			return null;
		}
	}

	function sameSelection(left: AuthoredSelection, right: AuthoredSelection): boolean {
		return left.anchor === right.anchor && left.head === right.head;
	}

	function observeSelectionChange(): void {
		if (!view || !refusedSelection) {
			return;
		}
		const current = readBrowserSelection(view);
		const { browser } = refusedSelection;
		if (current && (!browser || !sameSelection(current, browser))) {
			refusedSelection = undefined;
		}
	}

	function refuseSelection(editor: EditorView): true {
		phase = 'selection-refused';
		selectionStatus = 'The selection could not be verified. Select the text again, then press x.';
		editError = selectionStatus;
		inspect(editor);
		return true;
	}

	function acceptReplacement(editor: EditorView, from: number, to: number, text: string): boolean {
		if (!armed) {
			return false;
		}
		const { selection, doc, tr } = editor.state;
		const browser = readBrowserSelection(editor);
		const model = { anchor: selection.anchor, head: selection.head };
		inputSelection = { model, browser };
		if (project && !pasteTrial && text === 'x' && !editor.composing) {
			if (!browser || !sameSelection(browser, model)) {
				refusedSelection = { browser };
				return refuseSelection(editor);
			}
			if (refusedSelection) {
				return refuseSelection(editor);
			}
		}
		selectionStatus = '';
		editError = null;
		return finishInput(editor, () => {
			if (
				pasteTrial ||
				editor.composing ||
				text !== 'x' ||
				from !== selection.from ||
				to !== selection.to ||
				from === to
			) {
				throw new Error('Expected x to replace the prepared selection');
			}
			if (project) {
				project.replaceAcrossAdjacentParagraphs(doc, selection, text);
			} else {
				editor.dispatch(tr.insertText(text));
			}
		});
	}

	function acceptPaste(editor: EditorView, slice: Slice): boolean {
		if (!armed) {
			return false;
		}
		const { selection, doc, tr } = editor.state;
		return finishInput(editor, () => {
			pastedSlice = slice.toJSON();
			if (!pasteTrial || editor.composing || selection.empty || !slice.eq(expectedPaste)) {
				throw new Error('Expected the sample HTML paste to replace the prepared selection');
			}
			if (project) {
				project.pasteAcrossAdjacentParagraphs(doc, selection, slice);
			} else {
				const replacement = tr
					.replaceSelection(slice)
					.setMeta('paste', true)
					.setMeta('uiEvent', 'paste');
				editor.dispatch(replacement);
			}
		});
	}

	function pasteSample(): void {
		if (view && armed) {
			view.focus();
			view.pasteHTML(pasteHtml);
		}
	}

	function start(source: Candidate, width: number): void {
		candidate = source;
		phase = 'selected';
		token = 0;
		armed = true;
		editError = null;
		refusedSelection = undefined;
		selectionStatus = '';
		inputSelection = null;
		pastedSlice = null;
		project = source === 'authored' ? new AuthoredProjectHistory(original) : undefined;
		setWidth(width);
		const editor = install(original);
		layout(editor);
		const positions = projectSelectionToLayout(editor.state.doc, original, range);
		const selected = TextSelection.create(editor.state.doc, positions.anchor, positions.head);
		editor.dispatch(editor.state.tr.setSelection(selected).setMeta('addToHistory', false));
		editor.focus();
		inspect(editor);
	}

	function narrow(): void {
		if (!view || armed) {
			return;
		}
		phase = 'narrowed';
		setWidth(260);
		if (project) {
			projectAuthored(view, project);
		} else {
			layout(view);
		}
		inspect(view);
	}

	function navigate(direction: 'undo' | 'redo'): void {
		if (!view || armed) {
			return;
		}
		phase = direction === 'undo' ? 'undone' : 'redone';
		if (project) {
			project[direction]();
			projectAuthored(view, project);
		} else {
			const command = direction === 'undo' ? undo : redo;
			command(view.state, view.dispatch);
			layout(view);
		}
		inspect(view);
	}

	function reopen(): void {
		if (!view || armed) {
			return;
		}
		const snapshot = readSnapshot(view);
		if (snapshot.content === null) {
			phase = 'reopen-refused';
			inspect(view);
			return;
		}
		phase = 'reopened';
		setWidth(450);
		const doc = decodeMarkedContent(snapshot.content);
		project = candidate === 'authored' ? new AuthoredProjectHistory(doc) : undefined;
		const editor = install(doc);
		layout(editor);
		inspect(editor);
	}

	onDestroy(() => view?.destroy());
</script>

<svelte:document onselectionchange={observeSelectionChange} />

<h1>Authored chapter save-source comparison</h1>
{#each [520, 360] as width (width)}
	<button onclick={() => start('marked', width)}>Mark layout at {width}</button>
	<button onclick={() => start('authored', width)}>Keep authored at {width}</button>
{/each}
{#if pasteTrial}
	<p>Start either trial, then paste the sample rich text into the prepared selection.</p>
	<button onclick={pasteSample}>Paste sample rich text</button>
{:else}
	<p>Start either trial, then press x to replace the prepared selection.</p>
{/if}
<button onclick={narrow}>Use narrower pages</button>
<button onclick={() => navigate('undo')}>Undo</button>
<button onclick={() => navigate('redo')}>Redo</button>
<button onclick={reopen}>Reopen chapter</button>
<button
	onmousedown={(event) => event.preventDefault()}
	onclick={() => {
		if (view) {
			inspect(view);
		}
	}}>Read current selection</button
>
<p role="status">{selectionStatus}</p>
<details>
	<summary>Inspect save-source comparison</summary>
	<output data-testid="authored-save-source-result">{summary}</output>
</details>
<section aria-label="Save-source chapter" bind:this={host}></section>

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
		width: var(--fixture-page-width, 520px);
		height: 256px;
		padding: 12px;
		border: 1px solid;
		margin-bottom: 12px;
	}
	section :global(.prosemirror-page > p) {
		margin: 0;
	}
</style>
