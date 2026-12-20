<script lang="ts">
	import { onMount } from 'svelte';
	import type { Node } from 'prosemirror-model';
	import { EditorState, TextSelection } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import {
		AuthoredProjectHistory,
		projectSelectionToLayout,
		type ProjectNote,
	} from './authored-project-history';
	import { encodeMarkedContent, markerSchema } from './layout-marker-model';
	import { countOverflowingPages, paginateMarkedView } from './measured-marker-layout';

	const { nodes, marks } = markerSchema;
	const note = { id: 'research-1', text: 'Check the harbor map.' };
	const standalone = { id: 'research-only', text: 'A note without an editor change.' };
	const replacement = 'See the harbor note';
	const project = new AuthoredProjectHistory(sample());
	let host: HTMLElement;
	let view: EditorView;
	let width = $state(520);
	let layingOut = false;
	let summary = $state('');
	let notes = $state<readonly ProjectNote[]>([]);

	function sample(): Node {
		const text = 'The harbor is quiet before the first ferry. '.repeat(34).trimEnd();
		const passage = markerSchema.text(text, [marks.bold.create()]);
		const paragraph = nodes.paragraph.createChecked({ indent: 2 }, passage);
		const final = nodes.paragraph.createChecked(
			null,
			markerSchema.text('After the authored break.'),
		);
		const page = nodes.page.createChecked({ index: 0 }, [
			paragraph,
			nodes.pageEnd.createChecked(),
			final,
		]);
		return nodes.doc.createChecked(null, page);
	}

	function inspect(): void {
		const { doc, selection } = view.state;
		const { $anchor: layoutAnchor, $head: layoutHead } = selection;
		const before = layoutHead.nodeBefore;
		notes = project.current.notes;
		summary = JSON.stringify({
			authored: encodeMarkedContent(project.current.doc),
			displayed: encodeMarkedContent(doc),
			notes,
			undo: project.undoDepth,
			redo: project.redoDepth,
			pages: doc.childCount,
			width: view.dom.firstElementChild?.getBoundingClientRect().width,
			overflowing: countOverflowingPages(view),
			selection: {
				text: doc.textBetween(selection.from, selection.to, '', ''),
				reversed: selection.anchor > selection.head,
				crossesPage: layoutAnchor.index(0) !== layoutHead.index(0),
				empty: selection.empty,
				beforeCaret: before?.text ?? null,
				beforeCaretLink: before?.marks.find((mark) => mark.type === marks.link)?.attrs.href ?? null,
			},
		});
	}

	function measure(): void {
		const { doc, selection } = project.current;
		host.style.setProperty('--fixture-page-width', `${width}px`);
		view.updateState(EditorState.create({ doc }));
		let nextToken = 0;
		layingOut = true;
		try {
			paginateMarkedView(view, () => {
				nextToken++;
				return `project-layout-${nextToken}`;
			});
		} finally {
			layingOut = false;
		}
		const mapped = projectSelectionToLayout(view.state.doc, doc, selection);
		const mappedSelection = TextSelection.create(view.state.doc, mapped.anchor, mapped.head);
		view.dispatch(view.state.tr.setSelection(mappedSelection));
	}

	function selectAcrossBreak(): void {
		const { doc } = view.state;
		for (let index = 1; index < doc.childCount; index++) {
			const left = doc.child(index - 1).lastChild;
			const right = doc.child(index).firstChild;
			if (
				left?.type !== nodes.paragraph ||
				right?.attrs.layoutIn == null ||
				left.attrs.layoutOut !== right.attrs.layoutIn
			) {
				continue;
			}
			const seam = doc.resolve(0).posAtIndex(index);
			const head = seam - 2 - Math.min(left.content.size, 4);
			const anchor = seam + 2 + Math.min(right.content.size, 4);
			view.dispatch(view.state.tr.setSelection(TextSelection.create(doc, anchor, head)));
			return;
		}
		throw new Error('Expected a measured paragraph split');
	}

	function replaceAndAddNote(): void {
		const { doc, selection } = view.state;
		project.replaceAndAddNote(doc, selection, replacement, note);
		measure();
	}

	function addStandaloneNote(): void {
		project.addNote(standalone);
		inspect();
	}

	function setNarrower(): void {
		width = 280;
		measure();
	}

	function navigate(direction: 'undo' | 'redo'): void {
		const before = project.current;
		if (!project[direction]()) {
			return;
		}
		if (before.doc === project.current.doc) {
			inspect();
		} else {
			measure();
		}
	}

	function onHistoryKey(event: KeyboardEvent): void {
		if (event.altKey || !(event.metaKey || event.ctrlKey) || event.key.toLowerCase() !== 'z') {
			return;
		}
		event.preventDefault();
		navigate(event.shiftKey ? 'redo' : 'undo');
	}

	onMount(() => {
		view = new EditorView(host, {
			state: EditorState.create({ doc: project.current.doc }),
			editable: () => false,
			dispatchTransaction(transaction) {
				if (transaction.docChanged && !layingOut) {
					throw new Error('The fixture view does not own authored edits');
				}
				view.updateState(view.state.apply(transaction));
				if (!layingOut) {
					inspect();
				}
			},
		});
		measure();
		return () => view.destroy();
	});
</script>

<svelte:window onkeydown={onHistoryKey} />
<h1>Authored project history experiment</h1>
<button onclick={selectAcrossBreak}>Select across an automatic page boundary</button>
<button onclick={replaceAndAddNote}>Replace and add linked note</button>
<button onclick={setNarrower}>Use narrower pages</button>
<button onclick={() => navigate('undo')}>Undo project action</button>
<button onclick={() => navigate('redo')}>Redo project action</button>
<section aria-label="Project notes">
	<h2>Project notes</h2>
	<button onclick={addStandaloneNote}>Add note only</button>
	<ul>
		{#each notes as item (item.id)}
			<li id={item.id}>{item.text}</li>
		{/each}
	</ul>
</section>
<details>
	<summary>Inspect project history</summary>
	<output data-testid="authored-project-history-result">{summary}</output>
</details>
<section aria-label="Project document projection" bind:this={host}></section>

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
