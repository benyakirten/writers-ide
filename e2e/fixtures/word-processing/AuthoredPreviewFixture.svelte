<script lang="ts">
	import { onMount } from 'svelte';
	import { baseKeymap } from 'prosemirror-commands';
	import { history, redo, redoDepth, undo, undoDepth } from 'prosemirror-history';
	import { keymap } from 'prosemirror-keymap';
	import { Schema } from 'prosemirror-model';
	import { EditorState, type Transaction } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import { nodes } from '$lib/editor/prosemirror/view/nodes';
	import { marks } from '$lib/editor/prosemirror/view/marks';
	import { PageLayoutManager } from '$lib/editor/state/pagination/page-layout.svelte';
	import { decodeAuthoredContent } from './authored-content-probe';
	import chapter from './authored-preview-chapter.json';
	import 'prosemirror-view/style/prosemirror.css';

	const { peer: _peer, ...paragraphAttrs } = nodes.paragraph.attrs ?? {};
	const authoredSchema = new Schema({
		nodes: {
			doc: { content: 'block+' },
			paragraph: { ...nodes.paragraph, attrs: paragraphAttrs },
			heading: nodes.heading,
			blockquote: nodes.blockquote,
			text: nodes.text,
			image: nodes.image,
			inlineBreak: nodes.inlineBreak,
			pageEnd: nodes.pageEnd,
		},
		marks,
	});
	const layout = new PageLayoutManager();
	let editorHost: HTMLElement;
	let previewHost: HTMLElement;
	let editor: EditorView;
	let preview: EditorView;
	let saved = $state<string>();
	let report = $state('');

	function openEditor(snapshot: string): EditorView {
		const doc = authoredSchema.nodeFromJSON(JSON.parse(snapshot));
		doc.check();
		const state = EditorState.create({ doc, plugins: [history(), keymap(baseKeymap)] });
		return new EditorView(editorHost, { state, dispatchTransaction: dispatchAuthored });
	}

	function dispatchAuthored(transaction: Transaction): void {
		const previous = editor.state;
		const next = previous.apply(transaction);
		editor.updateState(next);
		if (next.doc !== previous.doc) {
			refreshPreview();
		}
	}

	function refreshPreview(): void {
		const { doc } = editor.state;
		const authored = doc.toJSON();
		const initialPageTree = decodeAuthoredContent(JSON.stringify(authored.content));
		const state = EditorState.create({ doc: initialPageTree });
		if (preview) {
			preview.updateState(state);
		} else {
			preview = new EditorView(previewHost, { state, editable: () => false });
		}
		let measured = 0;
		for (const _page of layout.paginateRange('authored-preview', preview, 0, 32)) {
			measured++;
			if (measured >= 32) {
				throw new Error('Authored preview exceeded its page bound');
			}
		}
		inspect();
	}

	function inspect(): void {
		const { state } = editor;
		report = JSON.stringify({
			snapshot: JSON.stringify(state.doc.toJSON()),
			undo: undoDepth(state),
			redo: redoDepth(state),
			pages: preview.state.doc.childCount,
			saved,
		});
	}

	function setWidth(width: number): void {
		previewHost.style.setProperty('--preview-width', `${width}px`);
		refreshPreview();
	}

	function save(): void {
		saved = JSON.stringify(editor.state.doc.toJSON());
		inspect();
	}

	function reopen(): void {
		if (saved === undefined) {
			return;
		}
		editor.destroy();
		editor = openEditor(saved);
		refreshPreview();
	}

	onMount(() => {
		editor = openEditor(JSON.stringify(chapter));
		refreshPreview();
		return () => {
			preview.destroy();
			editor.destroy();
		};
	});
</script>

<h1>Authored editor and page preview</h1>
<p>
	Edit the chapter on the left. The preview is read-only. Save and reopen use an in-memory snapshot.
</p>
<button onclick={() => undo(editor.state, editor.dispatch)}>Undo edit</button>
<button onclick={() => redo(editor.state, editor.dispatch)}>Redo edit</button>
<button onclick={() => setWidth(280)}>Narrow preview</button>
<button onclick={() => setWidth(520)}>Wide preview</button>
<button onclick={save}>Save snapshot</button>
<button onclick={reopen} disabled={saved === undefined}>Reopen snapshot</button>
<output data-testid="authored-preview-report" hidden>{report}</output>
<div class="panes">
	<section aria-label="Authored chapter" class="editor" bind:this={editorHost}></section>
	<section aria-label="Page preview" class="preview" bind:this={previewHost}></section>
</div>

<style>
	.panes {
		display: flex;
		align-items: flex-start;
		gap: 12px;
	}
	.editor {
		width: 520px;
	}
	.panes :global(.ProseMirror) {
		font: 16px / 20px monospace;
	}
	.panes :global(img) {
		width: 24px;
		height: 16px;
	}
	.preview :global(.prosemirror-page) {
		box-sizing: border-box;
		width: var(--preview-width, 520px);
		height: 256px;
		padding: 12px;
		border: 1px solid;
		margin-bottom: 12px;
	}
	.preview :global(.prosemirror-page > p),
	.preview :global(.prosemirror-page > h2),
	.preview :global(.prosemirror-page blockquote),
	.preview :global(.prosemirror-page blockquote p) {
		margin: 0;
	}
</style>
