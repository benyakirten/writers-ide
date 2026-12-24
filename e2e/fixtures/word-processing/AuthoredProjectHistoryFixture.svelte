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
	import { planPrefixReuse } from './prefix-projection-plan';

	const { nodes, marks } = markerSchema;
	const note = { id: 'research-1', text: 'Check the harbor map.' };
	const standalone = { id: 'research-only', text: 'A note without an editor change.' };
	const replacement = 'See the harbor note';
	const project = new AuthoredProjectHistory(sample());
	let host: HTMLElement;
	let view: EditorView;
	let width = $state(520);
	let layingOut = false;
	let reuseSuffix = $state(false);
	let projected: { authored: Node; width: number } | undefined;
	let nextToken = 0;
	let summary = $state('');
	let notes = $state<readonly ProjectNote[]>([]);
	let keyboardArmed = $state(false);
	let keyboardTrial: { status: 'accepted' | 'rejected'; detail: string; editMs?: number } | null =
		null;
	let projectionWork: {
		mode: 'full' | 'prefix';
		suffixPages: number;
		retainedSuffixElements: number;
		before: number;
		after: number;
		pagesMeasured: number;
		layoutTransactions: number;
		retainedPageElements: number;
		lastPageContentUnchanged: boolean;
		lastPageElementRetained: boolean;
		projectionMs: number;
	} | null = null;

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
			keyboardTrial,
			projectionWork,
			selection: {
				from: selection.from,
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
		const before = Array.from(view.dom.children);
		const beforeElements = new Set(before);
		const previousLayout = view.state.doc;
		const previousLastPage = previousLayout.lastChild;
		const started = performance.now();
		const prefix =
			reuseSuffix && projected
				? planPrefixReuse(projected.authored, doc, previousLayout, projected.width, width)
				: null;
		host.style.setProperty('--fixture-page-width', `${width}px`);
		layingOut = true;
		try {
			if (prefix) {
				const tr = view.state.tr.replaceWith(0, prefix.end, prefix.page);
				view.dispatch(tr.setMeta('addToHistory', false));
			} else {
				view.updateState(EditorState.create({ doc }));
			}
			const work = paginateMarkedView(
				view,
				nextBoundary,
				prefix ? 'first-explicit-break' : 'document',
			);
			const suffixPages = prefix?.suffixPages ?? 0;
			const oldModelSuffix = previousLayout.children.slice(previousLayout.childCount - suffixPages);
			const newModelSuffix = view.state.doc.children.slice(view.state.doc.childCount - suffixPages);
			if (oldModelSuffix.some((page, index) => page !== newModelSuffix[index])) {
				throw new Error('Prefix measurement changed a retained page');
			}
			const mapped = projectSelectionToLayout(view.state.doc, doc, selection);
			const mappedSelection = TextSelection.create(view.state.doc, mapped.anchor, mapped.head);
			view.dispatch(view.state.tr.setSelection(mappedSelection));
			const after = Array.from(view.dom.children);
			const lastPage = view.state.doc.lastChild;
			const retained = after.filter((element) => beforeElements.has(element));
			const oldSuffix = before.slice(before.length - suffixPages);
			const newSuffix = after.slice(after.length - suffixPages);
			const retainedSuffix = newSuffix.filter((element, index) => element === oldSuffix[index]);
			projected = { authored: doc, width };
			projectionWork = {
				mode: prefix ? 'prefix' : 'full',
				suffixPages,
				retainedSuffixElements: retainedSuffix.length,
				before: before.length,
				after: after.length,
				...work,
				retainedPageElements: retained.length,
				lastPageContentUnchanged:
					!!previousLastPage && !!lastPage && previousLastPage.content.eq(lastPage.content),
				lastPageElementRetained: before.at(-1) === after.at(-1),
				projectionMs: performance.now() - started,
			};
		} finally {
			layingOut = false;
		}
		inspect();
	}

	function nextBoundary(): string {
		nextToken++;
		return `project-layout-${nextToken}`;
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

	function armKeyboardReplacement(): void {
		selectAcrossBreak();
		keyboardTrial = null;
		keyboardArmed = true;
		view.setProps({ editable: () => keyboardArmed });
		view.focus();
		inspect();
	}

	function finishKeyboardTrial(): void {
		keyboardArmed = false;
		view.setProps({ editable: () => false });
		measure();
	}

	function onTextInput(editor: EditorView, from: number, to: number, text: string): boolean {
		if (!keyboardArmed) {
			return false;
		}
		const { doc, selection } = editor.state;
		const started = performance.now();
		try {
			if (
				editor.composing ||
				!/^[ -~]$/.test(text) ||
				!(selection instanceof TextSelection) ||
				from !== selection.from ||
				to !== selection.to ||
				from === to
			) {
				throw new Error('Expected one printable ASCII key replacing the selected text');
			}
			project.replaceText(doc, selection, text);
			keyboardTrial = { status: 'accepted', detail: text, editMs: performance.now() - started };
		} catch (cause) {
			keyboardTrial = { status: 'rejected', detail: String(cause) };
		}
		finishKeyboardTrial();
		return true;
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
			handleTextInput: onTextInput,
			dispatchTransaction(transaction) {
				if (transaction.docChanged && !layingOut) {
					if (!keyboardArmed) {
						throw new Error('The fixture view does not own authored edits');
					}
					keyboardTrial = {
						status: 'rejected',
						detail: 'Browser sent a document change outside handleTextInput',
					};
					finishKeyboardTrial();
					return;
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
<button onclick={armKeyboardReplacement}>Try keyboard replacement</button>
{#if keyboardArmed}
	<p role="status">Type one printable ASCII character to replace the selection.</p>
{/if}
<label
	><input type="checkbox" bind:checked={reuseSuffix} /> Reuse pages after the explicit break</label
>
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
