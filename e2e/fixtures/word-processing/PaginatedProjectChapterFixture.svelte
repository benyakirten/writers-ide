<script lang="ts">
	import { onMount, tick } from 'svelte';
	import 'prosemirror-view/style/prosemirror.css';
	import { undo, redo, undoDepth } from 'prosemirror-history';
	import type { Node } from 'prosemirror-model';
	import { TextSelection } from 'prosemirror-state';
	import type { EditorView } from 'prosemirror-view';
	import { decodeChapter, createPreviewState } from '$lib/editor/local-project/document';
	import Paginator from '$lib/components/pagination/Paginator.svelte';
	import { PageQueue } from '$lib/components/pagination/queue.svelte';
	import { PageObserver } from '$lib/editor/state/page-observer.svelte';
	import { PageLayoutManager } from '$lib/editor/state/page-layout.svelte';
	import Editors from '$lib/editor/prosemirror/prose-mirror-editor.svelte';
	import { createView } from '$lib/editor/prosemirror/view/editor';
	import { PAGINATION_TRANSACTION_META_KEY } from '$lib/editor/prosemirror/view/constants';
	import editorEvents, {
		ProseMirrorEventBusEventType,
		type ProseMirrorEventBusEvent,
	} from '$lib/editor/state/event-bus.svelte';
	import { decodeAuthoredContent, encodeAuthoredContent } from './authored-content-probe';
	import { encodeMarkedContent, markerSchema } from './layout-marker-model';
	import {
		prepareJoinedHeadingEdit,
		prepareSingleHeadingHistory,
	} from './layout-marker-transactions';
	import { createMarkedPageProvenance } from './marked-page-provenance';

	const { marked = false, repair = false }: { marked?: boolean; repair?: boolean } = $props();
	const provenance = createMarkedPageProvenance();
	const markedLayout = new PageLayoutManager(provenance.hooks);

	const id = 'paginated-project-chapter-probe';
	const longText = 'The lantern swung above the empty road. '.repeat(11).trimEnd();
	const paragraph = (value: string, mark?: string) => ({
		type: 'paragraph',
		content: [{ type: 'text', text: value, ...(mark && { marks: [{ type: mark }] }) }],
	});
	const heading = (value: string) => ({
		type: 'heading',
		attrs: { level: 2 },
		content: [{ type: 'text', text: value }],
	});
	const encodeBody = (content: readonly object[]) => JSON.stringify({ type: 'doc', content });
	const bodies = {
		first: encodeBody([
			heading('First chapter'),
			{ type: 'paragraph' },
			paragraph('The door was open.', 'bold'),
			{ type: 'pageEnd' },
			paragraph(longText, 'italic'),
		]),
		second: encodeBody([heading('Second chapter'), paragraph('A different chapter.')]),
		heading: encodeBody([heading(longText)]),
		many: encodeBody(
			Array.from({ length: 12 }, (_, index) =>
				paragraph(`Paragraph ${index + 1}. ${longText}`, 'italic'),
			),
		),
	};
	type ChapterId = keyof typeof bodies;
	const captures = new Map<ChapterId, string>();
	let current: ChapterId = 'first';
	let width = $state(500);
	let mount: HTMLDivElement;
	let viewport: HTMLDivElement;
	let disposeView: (() => void) | undefined;
	let report = $state('');
	let source = $state('');
	let captured = $state('');
	let refusal = $state('');
	let layoutFault = $state('');
	let editedMarkedHeading = false;

	type ParagraphCounts = { nonempty: number; blank: number };
	type ReflowChange = { type: string; before: ParagraphCounts; after: ParagraphCounts };
	let reflowChanges: ReflowChange[] | undefined;

	function paragraphCounts(doc: Node): ParagraphCounts | undefined {
		try {
			const blocks: { type: string; content?: unknown[] }[] = JSON.parse(
				encodeAuthoredContent(doc),
			);
			const counts = { nonempty: 0, blank: 0 };
			for (const block of blocks) {
				if (block.type === 'paragraph') {
					if (block.content?.length) {
						counts.nonempty++;
					} else {
						counts.blank++;
					}
				}
			}
			return counts;
		} catch {
			return undefined;
		}
	}

	function recordReflow(change: { id: string; event: ProseMirrorEventBusEvent }): void {
		if (
			!reflowChanges ||
			change.id !== id ||
			change.event.type !== ProseMirrorEventBusEventType.PreUpdate
		) {
			return;
		}
		const { tr } = change.event;
		const meta = tr.getMeta(PAGINATION_TRANSACTION_META_KEY);
		if (!tr.docChanged || typeof meta?.type !== 'string') {
			return;
		}
		const before = paragraphCounts(tr.before);
		const after = paragraphCounts(tr.doc);
		if (before && after && (before.blank !== after.blank || before.nonempty !== after.nonempty)) {
			reflowChanges.push({ type: meta.type, before, after });
		}
	}

	function reflowMarkedChapter(): void {
		const view = Editors.get(id)?.view;
		if (!marked || !view || layoutFault) {
			return;
		}
		try {
			let steps = 0;
			for (const _ of markedLayout.paginateRange(id, view, 0)) {
				steps++;
				if (steps >= 40) {
					throw new Error('Marked paginator exceeded the fixture step limit');
				}
			}
		} catch (error) {
			layoutFault = error instanceof Error ? error.message : String(error);
		}
	}

	function replaceJoinedHeading(view: EditorView, event: InputEvent): boolean {
		const text = event.data;
		if (
			!event.cancelable ||
			event.inputType !== 'insertText' ||
			!text ||
			event.isComposing ||
			view.composing
		) {
			return false;
		}
		const state = view.state;
		const layout = prepareJoinedHeadingEdit(state, text);
		if (!layout) {
			return false;
		}
		event.preventDefault();
		view.dispatch(layout);
		if (view.state !== state) {
			view.dispatch(view.state.tr.insertText(text).scrollIntoView());
			editedMarkedHeading = true;
		}
		return true;
	}

	function open(chapter: ChapterId): void {
		disposeView?.();
		current = chapter;
		editedMarkedHeading = false;
		reflowChanges = undefined;
		source = captures.get(chapter) ?? bodies[chapter];
		const draft = decodeChapter(source);
		const { doc } = createPreviewState(draft);
		const initial = marked ? markerSchema.nodeFromJSON(doc.toJSON()) : doc;
		disposeView = createView(id, chapter, initial, mount, viewport);
		if (marked && repair && chapter === 'heading') {
			Editors.get(id)?.view.setProps({ handleDOMEvents: { beforeinput: replaceJoinedHeading } });
		}
		viewport.scrollTop = 0;
		report = '';
		refusal = '';
		layoutFault = '';
		reflowMarkedChapter();
	}

	async function changePageWidth(): Promise<void> {
		width = width === 500 ? 250 : 500;
		await tick();
		if (marked) {
			reflowMarkedChapter();
		} else {
			reflowChanges ??= [];
			PageObserver.invalidateAll();
		}
	}

	function inspect(): void {
		const entry = Editors.get(id);
		if (!entry) {
			return;
		}
		const observer = PageObserver.map[entry.viewId];
		const { state } = entry.view;
		const { doc } = state;
		const settled =
			!!observer &&
			observer.paginatedTo >= PageObserver.target(observer) &&
			!PageQueue.jobs.some((job) => job.viewId === entry.viewId);
		report = JSON.stringify({
			settled: marked ? !layoutFault : settled,
			pages: doc.childCount,
			viewedPage: observer?.viewedPage,
			paginatedTo: marked ? doc.childCount : observer?.paginatedTo,
			markers: marked ? provenance.counts : undefined,
			undoDepth: undoDepth(state),
			pageWidth: width,
			document: doc.toJSON(),
			reflowChanges,
		});
	}

	function snapshot(): void {
		const entry = Editors.get(id);
		if (!entry) {
			return;
		}
		captured = '';
		refusal = '';
		try {
			if (layoutFault) {
				throw new Error(layoutFault);
			}
			const projected = marked
				? encodeMarkedContent(entry.view.state.doc)
				: encodeAuthoredContent(entry.view.state.doc);
			const blocks: unknown = JSON.parse(projected);
			const body = decodeChapter(JSON.stringify({ type: 'doc', content: blocks }));
			const normalized = createPreviewState(body).doc;
			if (!normalized.eq(decodeAuthoredContent(projected))) {
				throw new Error('The current project format cannot represent all of this formatting.');
			}
			// This is a candidate from the fixture encoder, not a safe production Save path.
			captured = JSON.stringify(body.toJSON());
			captures.set(current, captured);
		} catch (error) {
			refusal = error instanceof Error ? error.message : String(error);
		}
	}

	function history(command: typeof undo): void {
		const view = Editors.get(id)?.view;
		if (!view) {
			return;
		}
		if (editedMarkedHeading && command(view.state)) {
			try {
				const layout = prepareSingleHeadingHistory(view.state);
				if (layout.docChanged) {
					view.dispatch(layout);
				}
			} catch (error) {
				layoutFault = error instanceof Error ? error.message : String(error);
				return;
			}
		}
		command(view.state, (tr) => view.dispatch(tr));
		reflowMarkedChapter();
	}

	function selectAcrossMarkedBoundary(): void {
		const view = Editors.get(id)?.view;
		if (!view || !marked) {
			return;
		}
		let token: string | undefined;
		let from: number | undefined;
		let to: number | undefined;
		view.state.doc.descendants((node, position) => {
			if (!token && node.attrs.layoutOut) {
				token = node.attrs.layoutOut;
				from = position + node.nodeSize - 2;
			} else if (token && node.attrs.layoutIn === token) {
				to = position + 2;
			}
			return !node.isTextblock;
		});
		if (from !== undefined && to !== undefined) {
			const selection = TextSelection.create(view.state.doc, from, to);
			view.dispatch(view.state.tr.setSelection(selection).scrollIntoView());
			view.focus();
		}
	}

	function centerParagraph(): void {
		const view = Editors.get(id)?.view;
		if (!view) {
			return;
		}
		const paragraph = view.state.doc.firstChild?.lastChild;
		if (paragraph?.type.name === 'paragraph') {
			const position = view.state.doc.firstChild!.nodeSize - paragraph.nodeSize - 1;
			view.dispatch(
				view.state.tr.setNodeMarkup(position, undefined, { ...paragraph.attrs, align: 'center' }),
			);
		}
	}

	onMount(() => {
		open('first');
		const stop = editorEvents.subscribe(recordReflow);
		return () => {
			stop();
			disposeView?.();
		};
	});
</script>

{#if marked}
	<button onclick={reflowMarkedChapter}>Reflow marked pages</button>
	<button onclick={selectAcrossMarkedBoundary}>Select across marked boundary</button>
{:else}
	<Paginator />
{/if}
<button onclick={() => open('first')}>Open first chapter</button>
<button onclick={() => open('second')}>Open second chapter</button>
<button onclick={() => open('heading')}>Open long heading chapter</button>
<button onclick={() => open('many')}>Open long project chapter</button>
<button onclick={changePageWidth}>Change document page width</button>
<button onclick={() => history(undo)}>Undo chapter edit</button>
<button onclick={() => history(redo)}>Redo chapter edit</button>
<button onclick={centerParagraph}>Center paragraph</button>
<button onclick={inspect}>Inspect chapter pagination</button>
<button onclick={snapshot}>Capture candidate</button>
<output data-testid="project-page-source" hidden>{source}</output>
<output data-testid="project-page-state" hidden>{report}</output>
<output data-testid="project-page-capture" hidden>{captured}</output>
{#if refusal || layoutFault}<p role="alert">{refusal || layoutFault}</p>{/if}
<div
	class="viewport"
	data-testid="project-page-viewport"
	style:--fixture-width={`${width}px`}
	bind:this={viewport}
>
	<div bind:this={mount}></div>
</div>

<style>
	.viewport {
		height: 880px;
		overflow: auto;
	}
	.viewport :global(.ProseMirror) {
		font: 16px / 20px monospace;
	}
	.viewport :global(.prosemirror-page) {
		box-sizing: border-box;
		width: var(--fixture-width);
		height: 230px;
		padding: 12px;
		margin-block-end: 12px;
		border: 1px solid;
	}
	.viewport :global(.prosemirror-page > p),
	.viewport :global(.prosemirror-page > h2) {
		margin: 0;
	}
</style>
