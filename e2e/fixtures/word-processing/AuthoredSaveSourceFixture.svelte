<script lang="ts">
	import { onDestroy } from 'svelte';
	import { history, redo, redoDepth, undo, undoDepth } from 'prosemirror-history';
	import { Fragment, Slice, type Node } from 'prosemirror-model';
	import { EditorState, TextSelection } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import { AuthoredProjectHistory, projectSelectionToLayout } from './authored-project-history';
	import { decodeMarkedContent, encodeMarkedContent, markerSchema } from './layout-marker-model';
	import { layoutMarkerUndoRepair, promoteEditedFiller } from './layout-marker-transactions';
	import { countOverflowingPages, paginateMarkedView } from './measured-marker-layout';

	type Candidate = 'marked' | 'authored';
	type Phase =
		| 'selected'
		| 'edited'
		| 'narrowed'
		| 'undone'
		| 'redone'
		| 'reopened'
		| 'reopen-refused';
	const { nodes, marks } = markerSchema;
	const pasteTrial = new URLSearchParams(window.location.search).get('input') === 'paste';
	const pasteHtml =
		'<p style="text-align:left"><strong>Harbor order</strong> stays.</p><p style="text-align:left"><em>Keep the map</em> nearby.</p>';
	const original = sample();
	const range = authoredRange(original);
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
	let pastedSlice: unknown = null;
	let layoutError: string | null = null;
	let layoutTransactions = 0;
	let summary = $state('');

	function sample(): Node {
		const first = 'The lantern glowed over the empty harbor. '.repeat(22).trimEnd();
		const second = 'The ferry passed the bridge in the early mist. '.repeat(22).trimEnd();
		const page = nodes.page.createChecked({ index: 0 }, [
			nodes.paragraph.createChecked(),
			nodes.paragraph.createChecked({ indent: 2 }, markerSchema.text(first, [marks.bold.create()])),
			nodes.paragraph.createChecked(null, markerSchema.text(second, [marks.italic.create()])),
			nodes.pageEnd.createChecked(),
			nodes.paragraph.createChecked(null, markerSchema.text('Keep this after the explicit break.')),
		]);
		return nodes.doc.createChecked(null, page);
	}

	function samplePaste(): Slice {
		const first = nodes.paragraph.createChecked({ indent: 0, align: 'left' }, [
			markerSchema.text('Harbor order', [marks.bold.create()]),
			markerSchema.text(' stays.'),
		]);
		const second = nodes.paragraph.createChecked({ indent: 0, align: 'left' }, [
			markerSchema.text('Keep the map', [marks.italic.create()]),
			markerSchema.text(' nearby.'),
		]);
		return new Slice(Fragment.fromArray([first, second]), 1, 1);
	}

	function authoredRange(doc: Node): TextSelection {
		const page = doc.child(0);
		const firstStart = 2 + page.child(0).nodeSize;
		const secondStart = firstStart + page.child(1).nodeSize;
		return TextSelection.create(doc, secondStart + 24, firstStart + 16);
	}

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

	function acceptReplacement(editor: EditorView, from: number, to: number, text: string): boolean {
		if (!armed) {
			return false;
		}
		const { selection, doc, tr } = editor.state;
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
