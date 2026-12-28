<script module lang="ts">
	import type { CommitHistorySnapshot } from '$lib/editor/local-project/commit-history';

	export interface RestartGraphProbe {
		verify(history: CommitHistorySnapshot): Promise<void>;
		visit(id: string): Promise<void>;
	}
</script>

<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { invoke } from '@tauri-apps/api/core';
	import { createTaskService } from '@writers-ide/tasks';
	import { workQueue } from '$lib/editor/state/work-queue.svelte';
	import 'prosemirror-view/style/prosemirror.css';
	import { undo, redo, undoDepth } from 'prosemirror-history';
	import { Fragment, Slice, type Node } from 'prosemirror-model';
	import {
		manuscriptClipboardRetirement,
		manuscriptClipboardState,
		prepareAdjacentParagraphPaste,
		prepareChapterBoundaryEdit,
		prepareParagraphDeletion,
		projectSelectionToLayout,
	} from './authored-project-history';
	import { EditorState, Selection, TextSelection, type Transaction } from 'prosemirror-state';
	import { AddMarkStep, RemoveMarkStep } from 'prosemirror-transform';
	import { EditorView } from 'prosemirror-view';
	import TabState from '$lib/editor/state/tab-state.svelte';
	import type { CommitHistoryRevision } from '$lib/editor/local-project/commit-history';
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
	import { observePaginatorSteps, type PaginatorStepSample } from './paginator-step-probe';
	import GitTrialRevisionTree from './GitTrialRevisionTree.svelte';
	import {
		ProgressProbe,
		runWorkspaceScaling,
		type ScalingMetrics,
		type ViewportTailReport,
	} from './native-workspace-scaling';

	const {
		marked = false,
		repair = false,
		gitTrial = false,
		checkTrial = false,
		chooseCopy = false,
		checkCopy = false,
		contiguous = false,
		restartPhase,
		restartGraph,
		scalingChapters,
		cooperativeOpen = false,
		recordMode,
		stagedSwitch,
		manualRepeat = false,
		manualClipboard = false,
		scalingJump,
		inWorkspace = false,
	}: {
		marked?: boolean;
		repair?: boolean;
		gitTrial?: boolean;
		checkTrial?: boolean;
		chooseCopy?: boolean;
		checkCopy?: boolean;
		contiguous?: boolean;
		restartPhase?: 'write' | 'read';
		restartGraph?: RestartGraphProbe;
		scalingChapters?: number;
		cooperativeOpen?: boolean;
		recordMode?: 'sync' | 'cooperative';
		stagedSwitch?: 'sync' | 'cooperative' | 'viewport' | 'viewport-restart';
		manualRepeat?: boolean;
		manualClipboard?: boolean;
		scalingJump?: (id: string) => void;
		inWorkspace?: boolean;
	} = $props();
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
	let stageMount = $state<HTMLDivElement>();
	let disposeView: (() => void) | undefined;
	let discardStage: (() => void) | undefined;
	type ViewportTail = {
		view: EditorView;
		controller: AbortController;
		applying: boolean;
		steps: number;
		longestStepMs: number;
	};
	type ViewportResume = { view: EditorView; validTo: number; queued: boolean };
	let pendingTail: ViewportTail | undefined;
	let tailResume: ViewportResume | undefined;
	let observedPage: HTMLElement | undefined;
	let observedGeometry: string | undefined;
	let observedView: EditorView | undefined;
	let pageGeometryObserver: ResizeObserver | undefined;
	let geometryReflow: ViewportTail | undefined;
	let tailResult: Promise<ViewportTailReport> | undefined;
	let report = $state('');
	let source = $state('');
	let captured = $state('');
	let refusal = $state('');
	let layoutFault = $state('');
	let editedMarkedHeading = false;
	type OutlineChapter = { id: string; title: string };
	const copyMode = $derived(
		chooseCopy ||
			checkCopy ||
			(contiguous && (restartPhase !== undefined || scalingChapters !== undefined)),
	);
	const scalingProbe = new ProgressProbe();
	const fixtureLifetime = new AbortController();
	const benchmarkStepLimit = 128;
	const trialStepLimit = 40;
	const viewportFirst = $derived(
		stagedSwitch === 'viewport' || stagedSwitch === 'viewport-restart',
	);
	const verifiedWorkspace = $derived(
		inWorkspace && contiguous && copyMode && (scalingChapters === undefined || !!stagedSwitch),
	);
	type GitTrialState = {
		active: string;
		saved: string;
		parent: string | null;
		snapshot: { title: string; outline: OutlineChapter[]; documents: string[] };
		processId: number;
		nativeMs?: number;
		revisions: CommitHistoryRevision[];
	};
	type RevisionSwitch = 'undo' | 'visit' | 'reopen';
	type GitAction = 'status' | 'record' | 'save' | RevisionSwitch;
	type StagedRevision = { expected: Node; view: EditorView; dispose: () => void };
	let trial = $state<GitTrialState>();
	let trialTitle = $state('');
	let trialBusy = $state(false);
	let trialError = $state('');
	let trialLayoutDoc: Node | undefined;
	let trialChapter = $state(0);
	let trialDrafts = $state<string[]>([]);
	let previewMount = $state<HTMLDivElement>();
	let previewError = $state('');
	const nextChapterSource = $derived(
		inWorkspace && !contiguous ? trialDrafts[trialChapter + 1] : undefined,
	);

	export function projectNavigation() {
		return {
			loaded: !!trial,
			busy: trialBusy,
			chapters: trialOutline,
			currentId: trialOutline[trialChapter]?.id,
		};
	}

	export function commitHistory(): CommitHistorySnapshot | undefined {
		if (!trial) {
			return;
		}
		const { active, saved, revisions } = trial;
		return { active, saved, revisions };
	}

	export function visitRevision(id: string): Promise<void> {
		return runTrial('visit', id);
	}

	export function draftHasFocus(): boolean {
		return Editors.get(id)?.view.hasFocus() ?? false;
	}

	export function focusDraft(): boolean {
		const view = Editors.get(id)?.view;
		if (!view || trialBusy) {
			return false;
		}
		view.focus();
		return true;
	}

	export function navigateToChapter(chapterId: string): void {
		const index = trialOutline.findIndex(({ id }) => id === chapterId);
		selectTrialChapter(index);
	}

	$effect(() => {
		const body = nextChapterSource;
		if (!body || !previewMount) {
			return;
		}
		const { doc } = createPreviewState(decodeChapter(body));
		const markedDoc = markerSchema.nodeFromJSON(doc.toJSON());
		const state = EditorState.create({ doc: markedDoc });
		const preview = new EditorView(previewMount, { state, editable: () => false });
		previewError = '';
		try {
			let steps = 0;
			for (const _ of markedLayout.paginateRange(`${id}-preview`, preview, 0, 1)) {
				steps++;
				if (steps >= 8) {
					throw new Error('Could not lay out the next chapter preview.');
				}
			}
		} catch (error) {
			previewError = error instanceof Error ? error.message : String(error);
		}
		return () => preview.destroy();
	});
	let trialOutline = $state<OutlineChapter[]>([]);
	let copyExpected: Node | undefined;
	let copyAcceptedDoc: Node | undefined;
	type ManuscriptComposition = {
		view: EditorView;
		baseline: EditorState;
		supported: boolean;
		confirmed?: string;
	};
	let composition = $state.raw<ManuscriptComposition>();
	let compositionTimer: number | undefined;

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
		const metrics = scalingProbe.metrics;
		const start = metrics ? performance.now() : 0;
		let steps = 0;
		try {
			for (const _ of markedLayout.paginateRange(id, view, 0)) {
				steps++;
				if (steps >= trialStepLimit) {
					if (metrics) {
						metrics.capReached = true;
					}
					throw new Error('Marked paginator exceeded the fixture step limit');
				}
			}
		} catch (error) {
			layoutFault = error instanceof Error ? error.message : String(error);
		} finally {
			if (metrics) {
				metrics.paginationSteps += steps;
				metrics.reflowMs += performance.now() - start;
			}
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

	function trialBeforeInput(view: EditorView, event: InputEvent): boolean {
		if (replaceJoinedHeading(view, event)) {
			return true;
		}
		const { $from: from, $to: to } = view.state.selection;
		if (
			event.inputType === 'insertText' &&
			!event.isComposing &&
			from.sameParent(to) &&
			from.parent.isTextblock
		) {
			return false;
		}
		event.preventDefault();
		return true;
	}

	function clearManuscriptComposition(): void {
		window.clearTimeout(compositionTimer);
		compositionTimer = undefined;
		composition = undefined;
	}

	function beginManuscriptComposition(view: EditorView): boolean {
		if (pendingTail?.view === view) {
			pendingTail.controller.abort();
		}
		if (composition?.confirmed !== undefined) {
			settleManuscriptComposition(composition);
		}
		if (composition || trialBusy || !trial) {
			return false;
		}
		const baseline = view.state;
		const { selection } = baseline;
		const from = selection.$from;
		let supported = false;
		if (
			selection instanceof TextSelection &&
			from.depth === 2 &&
			from.parent.isTextblock &&
			!from.parent.attrs.layoutFiller &&
			from.sameParent(selection.$to)
		) {
			try {
				verifyCopyCandidate(baseline.doc);
				supported = true;
			} catch {
				// An unverified baseline cannot accept a composition edit.
			}
		}
		composition = { view, baseline, supported };
		trialError = '';
		return false;
	}

	function finishManuscriptComposition(view: EditorView, event: CompositionEvent): boolean {
		const pending = composition;
		if (pending?.view === view) {
			pending.confirmed = event.data;
			window.clearTimeout(compositionTimer);
			// ProseMirror can flush the final DOM changes after compositionend and runs cleanup after 20 ms.
			compositionTimer = window.setTimeout(() => settleManuscriptComposition(pending), 40);
		}
		return false;
	}

	function restoreCompositionBaseline(view: EditorView, baseline: EditorState): void {
		const wasVerified = copyAcceptedDoc === baseline.doc;
		const transaction = view.state.tr.setMeta('addToHistory', false);
		if (!view.state.doc.eq(baseline.doc)) {
			transaction.replaceWith(0, transaction.doc.content.size, baseline.doc.content);
		}
		const selection = Selection.fromJSON(transaction.doc, baseline.selection.toJSON());
		transaction.setSelection(selection).setStoredMarks(baseline.storedMarks);
		view.dispatch(transaction);
		if (wasVerified && view.state.doc.eq(baseline.doc)) {
			copyAcceptedDoc = view.state.doc;
		}
	}

	function settleManuscriptComposition(pending: ManuscriptComposition): void {
		const { view, baseline, confirmed, supported } = pending;
		if (composition !== pending || confirmed === undefined || view.isDestroyed || view.composing) {
			return;
		}
		try {
			if (!confirmed) {
				// A canceled candidate must not remove the original selected text.
				restoreCompositionBaseline(view, baseline);
				trialError = '';
				return;
			}
			if (!supported) {
				throw new Error('Compose within a single displayed text block. The draft was restored.');
			}
			const authored = encodeCandidate(baseline.tr.insertText(confirmed).doc);
			if (!encodeCandidate(view.state.doc).eq(authored)) {
				throw new Error('The trial could not verify the confirmed text. The draft was restored.');
			}
			copyExpected = authored;
			copyAcceptedDoc = view.state.doc;
			trialError = '';
		} catch (error) {
			restoreCompositionBaseline(view, baseline);
			trialError = error instanceof Error ? error.message : String(error);
		} finally {
			clearManuscriptComposition();
			if (tailResume?.view === view) {
				queueViewportResume(tailResume);
			}
		}
	}

	function copyBeforeInput(view: EditorView, event: InputEvent): boolean {
		if (composition?.view === view) {
			if (
				event.isComposing ||
				event.inputType === 'insertCompositionText' ||
				event.inputType === 'deleteCompositionText' ||
				event.inputType === 'insertFromComposition' ||
				(event.inputType === 'insertText' && event.data === composition.confirmed)
			) {
				return false;
			}
			event.preventDefault();
			return true;
		}
		event.preventDefault();
		try {
			if (
				!event.cancelable ||
				event.inputType !== 'insertText' ||
				!event.data ||
				event.isComposing ||
				view.composing
			) {
				throw new Error(
					'This copy trial accepts only plain-text insertion and verified heading replacements.',
				);
			}
			const current = view.state;
			verifyCopyCandidate(current.doc);
			if (contiguous && editChapterBoundary(view, { kind: 'replace', text: event.data })) {
				return true;
			}
			const layout = prepareJoinedHeadingEdit(current, event.data);
			const { $from: from, $to: to } = current.selection;
			if (!layout && (!from.sameParent(to) || !from.parent.isTextblock)) {
				throw new Error(
					'The copy trial cannot verify this selection. The draft was left in place.',
				);
			}
			const editState = layout ? current.apply(layout) : current;
			const edit = editState.tr.insertText(event.data);
			const expected = encodeCandidate(edit.doc);
			if (layout) {
				view.dispatch(layout);
			}
			view.dispatch(view.state.tr.insertText(event.data).scrollIntoView());
			if (!encodeCandidate(view.state.doc).eq(expected)) {
				throw new Error('The editor changed the text unexpectedly. No revision was written.');
			}
			copyExpected = expected;
			copyAcceptedDoc = view.state.doc;
			trialError = '';
		} catch (error) {
			trialError = error instanceof Error ? error.message : String(error);
		}
		return true;
	}

	function copyPaste(view: EditorView, _event: ClipboardEvent, slice: Slice): boolean {
		trialError = '';
		try {
			const { doc, selection } = view.state;
			const browser = view.dom.ownerDocument.getSelection();
			if (
				trialBusy ||
				view.composing ||
				!(selection instanceof TextSelection) ||
				selection.empty ||
				browser?.rangeCount !== 1 ||
				!browser.anchorNode ||
				!browser.focusNode ||
				!view.dom.contains(browser.anchorNode) ||
				!view.dom.contains(browser.focusNode) ||
				view.posAtDOM(browser.anchorNode, browser.anchorOffset) !== selection.anchor ||
				view.posAtDOM(browser.focusNode, browser.focusOffset) !== selection.head
			) {
				throw new Error('Select the text again before pasting. The draft was left in place.');
			}
			verifyCopyCandidate(doc);
			const authored = markerSchema.nodeFromJSON(createPreviewState(copyExpected!).doc.toJSON());
			const supported = copyPasteSlice(slice);
			const { transaction } = prepareAdjacentParagraphPaste(authored, doc, selection, supported);
			const expected = encodeCandidate(transaction.doc);
			view.dispatch(
				view.state.tr
					.replaceWith(0, doc.content.size, transaction.doc.content)
					.setMeta('addToHistory', false),
			);
			reflowMarkedChapter();
			if (!encodeCandidate(view.state.doc).eq(expected)) {
				throw new Error(
					'Reflow changed the verified paste. The draft was left in place and no revision was written.',
				);
			}
			const caret = projectSelectionToLayout(
				view.state.doc,
				transaction.doc,
				transaction.selection,
			);
			const restored = TextSelection.create(view.state.doc, caret.anchor, caret.head);
			view.dispatch(view.state.tr.setSelection(restored).scrollIntoView());
			copyExpected = expected;
			copyAcceptedDoc = view.state.doc;
			trialLayoutDoc = view.state.doc;
		} catch (error) {
			trialError = error instanceof Error ? error.message : String(error);
		}
		return true;
	}

	function copyPasteSlice(slice: Slice): Slice {
		if (slice.openStart !== 1 || slice.openEnd !== 1 || slice.content.childCount !== 2) {
			throw new Error('Expected a paste slice with two open paragraphs.');
		}
		const paragraphs: Node[] = [];
		slice.content.forEach((block) => {
			const { align, indent, layoutIn, layoutOut, layoutFiller, peer } = block.attrs;
			if (
				block.type !== markerSchema.nodes.paragraph ||
				!block.textContent ||
				block.marks.length ||
				(indent !== 0 && indent !== 1) ||
				(align !== '' && align !== 'left' && align !== 'start') ||
				layoutIn != null ||
				layoutOut != null ||
				layoutFiller ||
				peer
			) {
				throw new Error('Paste two left-aligned paragraphs with plain, bold, or italic text.');
			}
			block.forEach((inline) => {
				if (
					!inline.isText ||
					inline.marks.some(
						({ type }) => type !== markerSchema.marks.bold && type !== markerSchema.marks.italic,
					)
				) {
					throw new Error(
						'This trial only accepts plain, bold, or italic text in pasted paragraphs.',
					);
				}
			});
			// These open edges join the surrounding text. Use the project format's default paragraph style.
			paragraphs.push(markerSchema.nodes.paragraph.createChecked(null, block.content));
		});
		return new Slice(Fragment.fromArray(paragraphs), 1, 1);
	}

	function clipboardState(view: EditorView, needsRange: boolean): EditorState {
		const { doc, selection } = view.state;
		const browser = view.dom.ownerDocument.getSelection();
		if (
			trialBusy ||
			view.composing ||
			composition ||
			!(selection instanceof TextSelection) ||
			(needsRange && selection.empty) ||
			browser?.rangeCount !== 1 ||
			!browser.anchorNode ||
			!browser.focusNode ||
			!view.dom.contains(browser.anchorNode) ||
			!view.dom.contains(browser.focusNode) ||
			view.posAtDOM(browser.anchorNode, browser.anchorOffset) !== selection.anchor ||
			view.posAtDOM(browser.focusNode, browser.focusOffset) !== selection.head
		) {
			throw new Error(
				'Select the text again before using the clipboard. The draft was left in place.',
			);
		}
		const authored = verifyCopyCandidate(doc);
		return manuscriptClipboardState(authored, doc, selection);
	}

	function manuscriptClipboardSlice(slice: Slice): Slice {
		const unsupported =
			'Use paragraphs or complete headings with plain, bold, or italic text for this clipboard trial.';
		if (slice.openStart > 1 || slice.openEnd > 1) {
			throw new Error(unsupported);
		}
		const blocks: Node[] = [];
		slice.content.forEach((block, _offset, index) => {
			if (block.type === markerSchema.nodes.chapterBoundary) {
				return;
			}
			if (block.type === markerSchema.nodes.pageEnd) {
				blocks.push(block);
				return;
			}
			const heading = block.type === markerSchema.nodes.heading;
			if (
				(!heading && block.type !== markerSchema.nodes.paragraph) ||
				block.attrs.peer ||
				block.attrs.layoutFiller ||
				block.attrs.layoutIn ||
				block.attrs.layoutOut
			) {
				throw new Error(unsupported);
			}
			const { level } = block.attrs;
			if (heading) {
				const openStart = index === 0 && slice.openStart > 0;
				const openEnd = index === slice.content.childCount - 1 && slice.openEnd > 0;
				if (openStart || openEnd || !Number.isInteger(level) || level < 1 || level > 6) {
					throw new Error(unsupported);
				}
			}
			block.forEach((inline) => {
				if (
					!inline.isText ||
					inline.marks.some(
						({ type }) => type !== markerSchema.marks.bold && type !== markerSchema.marks.italic,
					)
				) {
					throw new Error('Use plain, bold, or italic text for this clipboard trial.');
				}
			});
			blocks.push(block.type.createChecked(heading ? { level } : null, block.content));
		});
		if (blocks.length === 0) {
			throw new Error('There is no supported text to transfer.');
		}
		return new Slice(Fragment.fromArray(blocks), slice.openStart, slice.openEnd);
	}

	function serializeManuscriptSelection(view: EditorView, state: EditorState) {
		const { from, to } = state.selection;
		// The authored page is a temporary wrapper, not part of the clipboard slice.
		const selected = state.doc.firstChild!.slice(from - 1, to - 1, true);
		return view.serializeForClipboard(manuscriptClipboardSlice(selected));
	}

	function copyOrCutManuscript(view: EditorView, event: ClipboardEvent): boolean {
		event.preventDefault();
		trialError = '';
		try {
			const clipboard = event.clipboardData;
			if (!clipboard) {
				throw new Error('The system clipboard is unavailable.');
			}
			const state = clipboardState(view, true);
			const { dom, text } = serializeManuscriptSelection(view, state);
			const writeClipboard = () => {
				clipboard.clearData();
				clipboard.setData('text/html', dom.innerHTML);
				clipboard.setData('text/plain', text);
			};
			if (event.type === 'cut') {
				const retiredId = manuscriptClipboardRetirement(state);
				applyManuscriptEdit(view, state.tr.deleteSelection(), {
					retiredId,
					writeCutClipboard: writeClipboard,
					viewportLayout: stagedSwitch === 'viewport-restart',
				});
			} else {
				writeClipboard();
			}
		} catch (error) {
			trialError = error instanceof Error ? error.message : String(error);
		}
		return true;
	}

	type PastePhase =
		| 'input'
		| 'draft'
		| 'stageMount'
		| 'paginator'
		| 'caretVerification'
		| 'stageDispose'
		| 'liveUpdate'
		| 'publish';
	type PasteProfile = {
		phaseStart: number;
		phasesMs: Partial<Record<PastePhase, number>>;
		stageFrom?: number;
		stageSteps?: number;
		unmountedBlocks?: number;
		unmountedLeadingPages?: number;
		paginatorSteps?: PaginatorStepSample[];
		tracePaginator?: boolean;
	};
	let viewportPasteProfiling: 'phases' | 'breakdown' | 'trace' | undefined;
	type PasteStage = 'through-break' | 'local';
	let viewportPasteStage: PasteStage | undefined;

	function finishPastePhase(profile: PasteProfile | undefined, phase: PastePhase): void {
		if (profile) {
			const now = performance.now();
			profile.phasesMs[phase] = (profile.phasesMs[phase] ?? 0) + now - profile.phaseStart;
			profile.phaseStart = now;
		}
	}

	function pasteManuscript(view: EditorView, _event: ClipboardEvent, slice: Slice): boolean {
		trialError = '';
		const start = viewportPasteProfiling ? performance.now() : undefined;
		const pasteProfile: PasteProfile | undefined =
			start === undefined
				? undefined
				: {
						phaseStart: start,
						phasesMs: {},
						paginatorSteps: viewportPasteProfiling === 'phases' ? undefined : [],
						tracePaginator: viewportPasteProfiling === 'trace',
					};
		try {
			checkViewportPageGeometry(view);
			if (geometryReflow?.view === view) {
				throw new Error('Wait for the new page layout before pasting.');
			}
			const state = clipboardState(view, false);
			const retiredId = manuscriptClipboardRetirement(state);
			const supported = manuscriptClipboardSlice(slice);
			const replacement = state.tr.replaceSelection(supported);
			const { $from: from, $to: to } = state.selection;
			const pasteStage = from.sameParent(to) ? viewportPasteStage : undefined;
			finishPastePhase(pasteProfile, 'input');
			applyManuscriptEdit(view, replacement, {
				retiredId,
				viewportLayout: stagedSwitch === 'viewport-restart',
				pasteStage,
				pasteProfile,
			});
			if (pasteProfile && start !== undefined) {
				finishPastePhase(pasteProfile, 'publish');
				const {
					phasesMs,
					stageFrom,
					stageSteps,
					unmountedBlocks,
					unmountedLeadingPages,
					paginatorSteps,
					phaseStart: end,
				} = pasteProfile;
				viewport.dispatchEvent(
					new CustomEvent('viewport-paste-profile', {
						bubbles: true,
						detail: {
							phasesMs,
							stageFrom,
							stageSteps,
							unmountedBlocks,
							unmountedLeadingPages,
							paginatorSteps,
							handlerMs: end - start,
						},
					}),
				);
			}
		} catch (error) {
			trialError = error instanceof Error ? error.message : String(error);
		}
		return true;
	}

	function verifyCopyCandidate(doc: Node): Node {
		if (copyExpected && doc === copyAcceptedDoc && encodeCandidate(doc).eq(copyExpected)) {
			return copyExpected;
		}
		throw new Error(
			'The trial cannot verify the paginated chapter. The draft was left in place and no revision was written.',
		);
	}

	function editChapterBoundary(
		view: EditorView,
		edit: Parameters<typeof prepareChapterBoundaryEdit>[3],
	): boolean {
		const { doc, selection } = view.state;
		if (!copyExpected || !(selection instanceof TextSelection) || view.composing || trialBusy) {
			return false;
		}
		const prepared = prepareChapterBoundaryEdit(copyExpected, doc, selection, edit);
		if (!prepared) {
			return false;
		}
		applyManuscriptEdit(view, prepared.transaction, { retiredId: prepared.retiredId });
		return true;
	}

	type ViewportEditOptions = {
		writeCutClipboard?: () => void;
		pasteStage?: PasteStage;
		pasteProfile?: PasteProfile;
	};
	type ManuscriptEditOptions = ViewportEditOptions & {
		retiredId?: string;
		viewportLayout?: boolean;
	};

	function applyManuscriptEdit(
		view: EditorView,
		transaction: Transaction,
		{ retiredId, viewportLayout, ...viewportOptions }: ManuscriptEditOptions,
	): void {
		const retiredIndex = retiredId ? trialOutline.findIndex(({ id }) => id === retiredId) : -1;
		if (retiredId && retiredIndex < 1) {
			throw new Error('The trial cannot verify the retired chapter.');
		}
		const outline = retiredId ? trialOutline.filter(({ id }) => id !== retiredId) : trialOutline;
		const expected = encodeCandidate(transaction.doc, outline);
		const bodies = captureManuscriptBodies(encodeMarkedContent(expected), outline);
		const drafts = outline.map(({ id }, index) => {
			const previous = trialOutline.findIndex((chapter) => chapter.id === id);
			const body = trialDrafts[previous];
			return bodies[index].eq(decodeChapter(body)) ? body : JSON.stringify(bodies[index].toJSON());
		});
		let readyTo: number | undefined;
		if (viewportLayout) {
			finishPastePhase(viewportOptions.pasteProfile, 'draft');
			readyTo = applyViewportEdit(view, transaction, expected, outline, viewportOptions);
			finishPastePhase(viewportOptions.pasteProfile, 'liveUpdate');
		} else {
			viewportOptions.writeCutClipboard?.();
			view.dispatch(
				view.state.tr
					.replaceWith(0, view.state.doc.content.size, transaction.doc.content)
					.setMeta('addToHistory', false),
			);
			reflowMarkedChapter();
			if (!encodeCandidate(view.state.doc, outline).eq(expected)) {
				throw new Error('Reflow changed the verified manuscript edit. No revision was written.');
			}
			const { anchor, head } = projectSelectionToLayout(
				view.state.doc,
				transaction.doc,
				transaction.selection,
			);
			const caret = TextSelection.create(view.state.doc, anchor, head);
			view.dispatch(view.state.tr.setSelection(caret).scrollIntoView());
		}
		trialOutline = outline;
		trialDrafts = drafts;
		if (retiredId) {
			trialChapter = retiredIndex - 1;
		}
		copyExpected = expected;
		copyAcceptedDoc = view.state.doc;
		if (readyTo === undefined) {
			trialLayoutDoc = view.state.doc;
		} else {
			pendingTail?.controller.abort();
			tailResume = { view, validTo: readyTo, queued: false };
			startViewportTail(view, expected, readyTo);
		}
		trialError = '';
	}

	function pasteStageEndAtBreak(authoredPage: Node, caret: number): number {
		let end = authoredPage.content.size;
		authoredPage.forEach((block, offset) => {
			// The authored page is a wrapper, so its content starts at document position 1.
			if (block.type === markerSchema.nodes.pageEnd && offset + 1 > caret) {
				end = Math.min(end, offset + block.nodeSize);
			}
		});
		return end;
	}

	function seedViewportEditLayout(
		view: EditorView,
		transaction: Transaction,
		pasteStage?: PasteStage,
	): { initial: Node; from: number; leading: Fragment; unmounted: Fragment } {
		const { doc, selection } = view.state;
		const validTo = tailResume?.view === view ? tailResume.validTo : 0;
		let from = Math.min(validTo, Math.max(0, selection.$from.index(0) - 1));
		// Keep only complete authored blocks in the retained pages. A split block must
		// travel with the suffix so its matching tokens are never separated by the edit.
		while (from > 0) {
			const last = doc.child(from - 1).lastChild;
			if (last && !last.attrs.layoutFiller && last.attrs.layoutOut == null) {
				break;
			}
			from--;
		}
		const pages: Node[] = [];
		let retainedBlocks = 0;
		for (let index = 0; index < from; index++) {
			const page = doc.child(index);
			pages.push(page);
			page.forEach((block) => {
				if (!block.attrs.layoutFiller && block.attrs.layoutIn == null) {
					retainedBlocks++;
				}
			});
		}
		const authoredPage = transaction.doc.child(0);
		let suffixOffset = 0;
		for (let index = 0; index < retainedBlocks; index++) {
			suffixOffset += authoredPage.child(index).nodeSize;
		}
		const end = pasteStage
			? pasteStageEndAtBreak(authoredPage, transaction.selection.head)
			: authoredPage.content.size;
		const mounted = authoredPage.content.cut(suffixOffset, end);
		const unmounted = authoredPage.content.cut(end);
		// The retained prefix already ends at a complete block. The paginator starts
		// after it and only looks forward, so the hidden view need not render it.
		const leading = pasteStage === 'local' ? Fragment.fromArray(pages) : Fragment.empty;
		const stageFrom = from - leading.childCount;
		const stagePage = markerSchema.nodes.page.createChecked({ index: stageFrom }, mounted);
		const stagePages = leading.childCount ? [stagePage] : [...pages, stagePage];
		const initial = markerSchema.nodes.doc.createChecked(null, stagePages);
		return { initial, from: stageFrom, leading, unmounted };
	}

	function restoreUnmountedPasteContent(
		stageDoc: Node,
		leading: Fragment,
		unmounted: Fragment,
	): Node {
		let doc = stageDoc;
		if (leading.childCount) {
			// Preserve the retained model nodes and restore the measured pages' absolute indexes.
			const measuredPages: Node[] = [];
			stageDoc.forEach((page, _offset, index) => {
				const attrs = { ...page.attrs, index: leading.childCount + index };
				measuredPages.push(page.type.create(attrs, page.content));
			});
			const content = leading.append(Fragment.fromArray(measuredPages));
			doc = stageDoc.copy(content);
		}
		if (unmounted.childCount === 0) {
			return doc;
		}
		if (doc.lastChild?.lastChild?.type !== markerSchema.nodes.pageEnd) {
			throw new Error('The staged layout lost the explicit break before the unmounted content.');
		}
		const nextPage = markerSchema.nodes.page.createChecked({ index: doc.childCount }, unmounted);
		return doc.copy(doc.content.append(Fragment.from(nextPage)));
	}

	function prepareViewportEdit(
		view: EditorView,
		transaction: Transaction,
		outline: OutlineChapter[],
		expected: Node,
		{ pasteProfile, pasteStage }: ViewportEditOptions,
	) {
		const { initial, from, leading, unmounted } = seedViewportEditLayout(
			view,
			transaction,
			pasteStage,
		);
		const stage = createTrialStage(initial);
		finishPastePhase(pasteProfile, 'stageMount');
		try {
			let steps = 0;
			const pages = markedLayout.paginateRange(id, stage.view, from);
			const samples = pasteProfile?.paginatorSteps;
			const stagedPages = samples
				? observePaginatorSteps(stage.view, pages, samples, pasteProfile?.tracePaginator)
				: pages;
			for (const stageReadyTo of stagedPages) {
				finishPastePhase(pasteProfile, 'paginator');
				try {
					steps++;
					if (steps >= trialStepLimit) {
						throw new Error(
							'The edit could not lay out the caret within the trial pagination limit.',
						);
					}
					if (stageReadyTo <= from) {
						continue;
					}
					const readyTo = stageReadyTo + leading.childCount;
					const doc = restoreUnmountedPasteContent(stage.view.state.doc, leading, unmounted);
					const { head } = projectSelectionToLayout(doc, transaction.doc, transaction.selection);
					if (doc.resolve(head).index(0) >= readyTo) {
						continue;
					}
					if (!encodeCandidate(doc, outline).eq(expected)) {
						throw new Error('Layout changed the verified edit. The draft was left in place.');
					}
					if (pasteProfile) {
						pasteProfile.stageFrom = from;
						pasteProfile.stageSteps = steps;
						pasteProfile.unmountedBlocks = unmounted.childCount;
						pasteProfile.unmountedLeadingPages = leading.childCount;
					}
					return { doc, head, readyTo };
				} finally {
					finishPastePhase(pasteProfile, 'caretVerification');
				}
			}
			throw new Error('The paginator stopped before the new caret was ready.');
		} finally {
			stage.dispose();
			finishPastePhase(pasteProfile, 'stageDispose');
		}
	}

	function applyViewportEdit(
		view: EditorView,
		transaction: Transaction,
		expected: Node,
		outline: OutlineChapter[],
		options: ViewportEditOptions,
	): number {
		const baseline = view.state;
		const { doc, head, readyTo } = prepareViewportEdit(
			view,
			transaction,
			outline,
			expected,
			options,
		);
		const replacement = baseline.tr.replaceWith(0, baseline.doc.content.size, doc.content);
		const caret = TextSelection.create(replacement.doc, head);
		replacement.setSelection(caret).scrollIntoView().setMeta('addToHistory', false);
		// For Cut, the browser only allows this write during the original event.
		options.writeCutClipboard?.();
		try {
			view.dispatch(replacement);
			if (!view.state.doc.eq(doc) || !view.state.selection.eq(caret)) {
				throw new Error(
					'The editor could not apply the verified edit. The draft was left in place.',
				);
			}
		} catch (error) {
			if (view.state !== baseline) {
				view.updateState(baseline);
			}
			throw error;
		}
		return readyTo;
	}

	type ManualRepeatRun = {
		key: 'backspace' | 'delete';
		presses: number;
		repeats: number;
		accepted: number;
		longestKeyMs: number;
		largestFrameGapMs: number;
		released: boolean;
	};
	let manualRepeatRun: ManualRepeatRun | undefined;
	let manualRepeatStatus = $state('Preparing the generated manuscript…');
	let manualClipboardStatus = $state('Preparing the generated manuscript…');

	function manualClipboardSelection(doc: Node): TextSelection {
		let left: { token: string; pos: number } | undefined;
		let selection: TextSelection | undefined;
		doc.descendants((block, offset) => {
			if (selection) {
				return false;
			}
			if (block.type !== markerSchema.nodes.paragraph) {
				return !block.isTextblock;
			}
			if (block.content.size >= 5) {
				const { layoutIn, layoutOut } = block.attrs;
				if (left && left.token === layoutIn) {
					selection = TextSelection.create(doc, offset + 6, left.pos);
				} else if (layoutOut) {
					left = { token: layoutOut, pos: offset + 1 + block.content.size - 5 };
				}
			}
			return false;
		});
		if (!selection) {
			throw new Error('No split paragraph was ready.');
		}
		return selection;
	}

	function manualChapterSelection(doc: Node): TextSelection {
		let before: number | undefined;
		let sawDivider = false;
		let selection: TextSelection | undefined;
		doc.descendants((block, offset) => {
			if (selection) {
				return false;
			}
			if (block.type === markerSchema.nodes.chapterBoundary) {
				sawDivider = true;
			}
			if (block.type !== markerSchema.nodes.paragraph) {
				return !block.isTextblock;
			}
			if (!block.attrs.layoutFiller && block.content.size >= 5) {
				if (!sawDivider) {
					before = offset + 1 + block.content.size - 5;
				} else if (before !== undefined) {
					selection = TextSelection.create(doc, offset + 6, before);
				}
			}
			return false;
		});
		if (!selection) {
			throw new Error('No chapter divider with text on both sides was ready.');
		}
		return selection;
	}

	function selectManualClipboardRange(boundary: 'page' | 'chapter'): void {
		try {
			const view = scalingView();
			const { doc } = view.state;
			const authored = verifyCopyCandidate(doc);
			const selection =
				boundary === 'page' ? manualClipboardSelection(doc) : manualChapterSelection(doc);
			const state = manuscriptClipboardState(authored, doc, selection);
			const { text } = serializeManuscriptSelection(view, state);
			view.focus();
			view.dispatch(view.state.tr.setSelection(selection).scrollIntoView());
			trialError = '';
			manualClipboardStatus = `Expected clipboard text: ${JSON.stringify(text)}. Use Copy, Cut, or Paste while the editor has focus.`;
		} catch (error) {
			manualClipboardStatus = error instanceof Error ? error.message : String(error);
		}
	}

	function armManualRepeat(key: ManualRepeatRun['key']): void {
		const view = scalingView();
		const { doc } = view.state;
		try {
			verifyCopyCandidate(doc);
			let position: number | undefined;
			doc.descendants((block, offset) => {
				if (position !== undefined) {
					return false;
				}
				if (block.type !== markerSchema.nodes.paragraph || block.content.size < 10) {
					return !block.isTextblock;
				}
				const backward = key === 'backspace';
				const boundary = backward ? block.attrs.layoutIn : block.attrs.layoutOut;
				if (boundary) {
					position = offset + 1 + (backward ? 5 : block.content.size - 5);
				}
				return false;
			});
			if (position === undefined) {
				throw new Error('No split paragraph was ready.');
			}
			manualRepeatRun = {
				key,
				presses: 0,
				repeats: 0,
				accepted: 0,
				longestKeyMs: 0,
				largestFrameGapMs: 0,
				released: false,
			};
			const caret = TextSelection.create(doc, position);
			view.focus();
			view.dispatch(view.state.tr.setSelection(caret).scrollIntoView());
			const label = key === 'backspace' ? 'Backspace' : 'Forward Delete';
			manualRepeatStatus = `Hold ${label} for about one second, then release.`;
		} catch (error) {
			manualRepeatRun = undefined;
			manualRepeatStatus = error instanceof Error ? error.message : String(error);
		}
	}

	function sampleManualRepeat(run: ManualRepeatRun, start: number): void {
		let previous = start;
		function sample() {
			if (manualRepeatRun !== run || fixtureLifetime.signal.aborted) {
				return;
			}
			const now = performance.now();
			run.largestFrameGapMs = Math.max(run.largestFrameGapMs, now - previous);
			previous = now;
			requestAnimationFrame(sample);
		}
		requestAnimationFrame(sample);
	}

	function finishManualRepeat(_view: EditorView, event: KeyboardEvent): boolean {
		const run = manualRepeatRun;
		if (!run || !event.isTrusted || event.key.toLowerCase() !== run.key || run.released) {
			return false;
		}
		run.released = true;
		manualRepeatStatus = 'Waiting for the final background layout…';
		void Promise.resolve(run.accepted ? tailResult : undefined).then((tail) => {
			requestAnimationFrame(() => {
				if (manualRepeatRun !== run || fixtureLifetime.signal.aborted) {
					return;
				}
				manualRepeatRun = undefined;
				const layout = tail ? `${tail.status} in ${tail.elapsedMs.toFixed(1)} ms` : 'not started';
				manualRepeatStatus = `${run.accepted}/${run.presses} edits applied (${run.repeats} repeats). Longest key handler: ${run.longestKeyMs.toFixed(1)} ms. Largest animation callback gap: ${run.largestFrameGapMs.toFixed(1)} ms. Final layout: ${layout}.`;
			});
		});
		return false;
	}

	function trialHistoryKey(view: EditorView, event: KeyboardEvent): boolean {
		if (contiguous && (event.isComposing || view.composing)) {
			return false;
		}
		const shortcut = event.metaKey || event.ctrlKey;
		const key = event.key.toLowerCase();
		if (
			contiguous &&
			!shortcut &&
			!event.altKey &&
			!event.shiftKey &&
			!composition &&
			!view.composing &&
			(key === 'backspace' || key === 'delete')
		) {
			const run = manualRepeatRun;
			const sample = run && !run.released && event.isTrusted && run.key === key ? run : undefined;
			const start = sample ? performance.now() : 0;
			try {
				const { doc, selection } = view.state;
				const authored = verifyCopyCandidate(doc);
				const direction = key === 'backspace' ? -1 : 1;
				if (
					stagedSwitch === 'viewport-restart' &&
					!trialBusy &&
					selection instanceof TextSelection
				) {
					const deletion = prepareParagraphDeletion(authored, doc, selection, direction);
					if (deletion) {
						applyManuscriptEdit(view, deletion, { viewportLayout: true });
						if (sample) {
							sample.accepted++;
						}
						return true;
					}
				}
				editChapterBoundary(view, { kind: 'delete', direction });
			} catch (error) {
				trialError = error instanceof Error ? error.message : String(error);
			} finally {
				if (sample) {
					if (sample.presses === 0) {
						sampleManualRepeat(sample, start);
					}
					sample.presses++;
					if (event.repeat) {
						sample.repeats++;
					}
					sample.longestKeyMs = Math.max(sample.longestKeyMs, performance.now() - start);
				}
			}
			return true;
		}
		if (!shortcut || (key !== 'z' && key !== 'y')) {
			return copyMode && (key === 'enter' || key === 'backspace' || key === 'delete');
		}
		if (key === 'z' && !event.shiftKey && trial?.parent) {
			void runTrial('undo');
		}
		return true;
	}

	function requireCapturableDraft(view: EditorView): void {
		if (composition || view.composing) {
			throw new Error('Finish composing text before changing revisions or chapters.');
		}
		if (!trialDrafts.length) {
			throw new Error('Finish editing before changing revisions or chapters.');
		}
	}

	function captureTrialChapter(view: EditorView): void {
		requireCapturableDraft(view);
		if (copyMode) {
			verifyCopyCandidate(view.state.doc);
		}
		if (view.state.doc !== trialLayoutDoc) {
			reflowMarkedChapter();
			trialLayoutDoc = view.state.doc;
		}
		captureTrialBodies(view);
	}

	function captureTrialBodies(view: EditorView): void {
		const body = encodeCandidate(view.state.doc);
		if (copyMode) {
			if (!copyExpected || !body.eq(copyExpected)) {
				throw new Error(
					'Reflow changed the verified chapter. The draft was left in place and no revision was written.',
				);
			}
			copyAcceptedDoc = view.state.doc;
		}
		if (contiguous) {
			storeManuscriptDrafts(body);
			return;
		}
		const previous = decodeChapter(trialDrafts[trialChapter]);
		if (!body.eq(previous)) {
			trialDrafts[trialChapter] = JSON.stringify(body.toJSON());
		}
	}

	function captureVerifiedManuscript(view: EditorView): void {
		requireCapturableDraft(view);
		const candidate = verifyCopyCandidate(view.state.doc);
		storeManuscriptDrafts(candidate);
	}

	function storeManuscriptDrafts(candidate: Node): void {
		const chapters = captureManuscriptBodies(encodeMarkedContent(candidate));
		trialDrafts = chapters.map((chapter, index) => {
			const previous = trialDrafts[index];
			return chapter.eq(decodeChapter(previous)) ? previous : JSON.stringify(chapter.toJSON());
		});
	}

	function jumpInManuscript(view: EditorView, chapter: number): void {
		const nextId = trialOutline[chapter].id;
		let currentId = trialOutline[0].id;
		let position: number | undefined;
		view.state.doc.descendants((node, offset) => {
			if (position !== undefined) {
				return false;
			}
			if (node.type === markerSchema.nodes.chapterBoundary) {
				currentId = node.attrs.nextId;
			}
			if (currentId === nextId && node.isTextblock && !node.attrs.layoutFiller) {
				position = offset + 1;
			}
			return !node.isTextblock;
		});
		if (position === undefined) {
			return;
		}
		const selection = TextSelection.create(view.state.doc, position);
		// ProseMirror only scrolls to selections inside the focused editor DOM.
		view.focus();
		view.dispatch(view.state.tr.setSelection(selection).scrollIntoView());
		trialChapter = chapter;
	}

	function selectTrialChapter(chapter: number): void {
		const view = Editors.get(id)?.view;
		if ((!contiguous && chapter === trialChapter) || !trialDrafts[chapter] || !view || trialBusy) {
			return;
		}
		if (composition || view.composing) {
			trialError = 'Finish composing text before changing revisions or chapters.';
			return;
		}
		trialError = '';
		if (contiguous) {
			jumpInManuscript(view, chapter);
			return;
		}
		try {
			captureTrialChapter(view);
			trialChapter = chapter;
			open('heading', trialDrafts[chapter]);
		} catch (error) {
			trialError = error instanceof Error ? error.message : String(error);
		}
	}

	function moveTrialChapter(offset: -1 | 1): void {
		const next = trialChapter + offset;
		const view = Editors.get(id)?.view;
		if (next < 0 || next >= trialOutline.length || !view || trialBusy) {
			return;
		}
		try {
			captureTrialChapter(view);
			const current = trialChapter;
			[trialOutline[current], trialOutline[next]] = [trialOutline[next], trialOutline[current]];
			[trialDrafts[current], trialDrafts[next]] = [trialDrafts[next], trialDrafts[current]];
			trialChapter = next;
			trialError = '';
		} catch (error) {
			trialError = error instanceof Error ? error.message : String(error);
		}
	}

	function loadTrial(next: GitTrialState, remount: boolean): void {
		const previousId = trialOutline[trialChapter]?.id;
		trial = next;
		trialTitle = next.snapshot.title;
		trialDrafts = [...next.snapshot.documents];
		trialOutline = next.snapshot.outline.map((chapter) => ({ ...chapter }));
		trialChapter = Math.max(
			0,
			trialOutline.findIndex(({ id }) => id === previousId),
		);
		if (remount) {
			open('heading', trialDrafts[trialChapter]);
		}
	}

	export async function openProjectCopy(): Promise<void> {
		if (!chooseCopy || trialBusy || trial) {
			return;
		}
		trialBusy = true;
		trialError = '';
		try {
			const next = await invoke<GitTrialState | null>('manuscript_history_copy_project');
			if (next) {
				loadTrial(next, true);
			}
		} catch (error) {
			trialError = error instanceof Error ? error.message : String(error);
		} finally {
			trialBusy = false;
		}
	}

	function draftMatches(
		snapshot: GitTrialState['snapshot'],
		bodies = trialDrafts.map(decodeChapter),
	): boolean {
		return (
			trialTitle === snapshot.title &&
			trialOutline.length === snapshot.outline.length &&
			bodies.length === snapshot.documents.length &&
			trialOutline.every(
				({ id, title }, index) =>
					id === snapshot.outline[index].id && title === snapshot.outline[index].title,
			) &&
			bodies.every((body, chapter) => body.eq(decodeChapter(snapshot.documents[chapter])))
		);
	}

	function hasUnrecordedEdits(view: EditorView | undefined, currentTrial: GitTrialState): boolean {
		if (!view) {
			return true;
		}
		try {
			const candidate = verifyCopyCandidate(view.state.doc);
			if (contiguous) {
				const bodies = captureManuscriptBodies(encodeMarkedContent(candidate));
				return !draftMatches(currentTrial.snapshot, bodies);
			}
			const bodies = trialDrafts.map(decodeChapter);
			bodies[trialChapter] = candidate;
			return !draftMatches(currentTrial.snapshot, bodies);
		} catch {
			return true;
		}
	}

	export async function closeProjectCopy(discard = false): Promise<'confirm' | undefined> {
		if (!chooseCopy || trialBusy || !trial) {
			return;
		}
		const view = Editors.get(id)?.view;
		if (composition || view?.composing) {
			trialError = 'Finish composing text before closing the project copy.';
			return;
		}
		if (!discard && (trial.active !== trial.saved || hasUnrecordedEdits(view, trial))) {
			return 'confirm';
		}
		pendingTail?.controller.abort();
		trialBusy = true;
		trialError = '';
		view?.setProps({ editable: () => false });
		try {
			await invoke('manuscript_history_close_copy');
			disposeView?.();
			disposeView = undefined;
			trial = undefined;
			trialTitle = '';
			trialOutline = [];
			trialDrafts = [];
			trialChapter = 0;
			trialLayoutDoc = undefined;
			copyExpected = undefined;
			copyAcceptedDoc = undefined;
			layoutFault = '';
		} catch (error) {
			trialError = error instanceof Error ? error.message : String(error);
		} finally {
			if (view && !view.isDestroyed) {
				view.setProps({ editable: () => true });
			}
			trialBusy = false;
		}
	}

	async function runTrial(kind: GitAction, target?: string): Promise<void> {
		if (trialBusy || (kind !== 'status' && !trial)) {
			return;
		}
		pendingTail?.controller.abort();
		trialError = '';
		if (verifiedWorkspace && trial && (kind === 'visit' || kind === 'undo' || kind === 'reopen')) {
			await switchVerifiedRevision(trial, kind, target);
			return;
		}
		let lockedView: EditorView | undefined;
		const benchmarkRecord = kind === 'record' ? recordMode : undefined;
		// Keep the historical layout measurements on their dedicated paths.
		const authoredWrite = verifiedWorkspace && (kind === 'record' || kind === 'save');
		try {
			const base = trial?.active;
			let request: object = { kind, base, ...(target ? { target } : {}) };
			if (trial) {
				const view = Editors.get(id)?.view;
				if (!view || !trialDrafts.length) {
					throw new Error('Expected an open chapter and project draft.');
				}
				if (benchmarkRecord) {
					if (composition || view.composing) {
						throw new Error('Finish composing text before recording the revision.');
					}
					lockedView = view;
					trialBusy = true;
					lockTrialInput(view);
					await captureBenchmarkRecord(view, benchmarkRecord === 'cooperative');
					if (
						fixtureLifetime.signal.aborted ||
						view.isDestroyed ||
						Editors.get(id)?.view !== view
					) {
						throw new Error('Record was cancelled before the write.');
					}
				} else if (authoredWrite) {
					captureVerifiedManuscript(view);
				} else {
					captureTrialChapter(view);
				}
				const saved = trial.snapshot;
				const unchanged = draftMatches(saved);
				if (kind === 'record') {
					if (unchanged) {
						return;
					}
					request = {
						kind,
						base,
						title: trialTitle,
						outline: trialOutline.map(({ id, title }) => ({ id, title })),
						documents: [...trialDrafts],
					};
					if (contiguous) {
						const kept = new Set(trialOutline.map(({ id }) => id));
						const retired = saved.outline.filter(({ id }) => !kept.has(id));
						request = { ...request, retiredChapterIds: retired.map(({ id }) => id) };
					}
				} else if (!unchanged) {
					throw new Error('Record the current edits before saving or changing revisions.');
				}
				lockedView = view;
			}
			trialBusy = true;
			if (lockedView && !benchmarkRecord) {
				if (authoredWrite) {
					lockTrialInput(lockedView);
				} else {
					lockedView.setProps({ editable: () => false });
				}
			}
			const metrics = scalingProbe.metrics;
			const start = metrics ? performance.now() : 0;
			const next = await invoke<GitTrialState>('manuscript_history_trial', { request });
			if (metrics) {
				metrics.invokeMs = performance.now() - start;
				metrics.nativeMs = next.nativeMs;
			}
			const applyStart = metrics ? performance.now() : 0;
			try {
				if (kind === 'status' && cooperativeOpen) {
					loadTrial(next, false);
					await openCooperatively();
				} else {
					loadTrial(next, kind !== 'record' && kind !== 'save');
				}
			} finally {
				if (metrics) {
					metrics.applySnapshotMs = performance.now() - applyStart;
				}
			}
		} catch (error) {
			trialError = error instanceof Error ? error.message : String(error);
		} finally {
			if (lockedView && !lockedView.isDestroyed) {
				if (benchmarkRecord || authoredWrite) {
					installTrialInput(lockedView);
				} else {
					lockedView.setProps({ editable: () => true });
				}
			}
			trialBusy = false;
		}
	}

	class UnconfirmedRevision extends Error {
		constructor() {
			super(
				'Could not confirm the current revision. Quit and reopen the trial before editing again.',
			);
		}
	}

	async function switchVerifiedRevision(
		base: GitTrialState,
		kind: RevisionSwitch,
		requested?: string,
	): Promise<void> {
		const view = Editors.get(id)?.view;
		const target = kind === 'undo' ? base.parent : kind === 'reopen' ? base.saved : requested;
		let mayUnlock = true;
		let locked = false;
		try {
			if (!view || !target) {
				throw new Error('There is no revision to restore.');
			}
			requireCapturableDraft(view);
			const sourceDoc = view.state.doc;
			const candidate = verifyCopyCandidate(sourceDoc);
			const chapters = captureManuscriptBodies(encodeMarkedContent(candidate));
			if (!draftMatches(base.snapshot, chapters)) {
				throw new Error('Record the current edits before saving or changing revisions.');
			}
			trialBusy = true;
			lockTrialInput(view);
			locked = true;
			const preview = await invokeStagedSwitch('inspectVisit', base.active, target);
			if (fixtureLifetime.signal.aborted) {
				return;
			}
			if (preview.active !== target) {
				throw new Error('The preview did not return the requested revision.');
			}
			const metrics = scalingProbe.metrics;
			const stageStart = metrics ? performance.now() : 0;
			let staged: StagedRevision;
			let prefixEnd: number | undefined;
			try {
				staged = stageRevision(preview.snapshot);
				if (viewportFirst) {
					prefixEnd = paginateViewportPrefix(staged.view, metrics);
				} else if (stagedSwitch) {
					await paginateLockedDraft(staged.view, stagedSwitch === 'cooperative', trialStepLimit);
				} else {
					paginateStagedRevision(staged.view);
				}
				if (!encodeCandidate(staged.view.state.doc, preview.snapshot.outline).eq(staged.expected)) {
					throw new Error('Pagination could not verify the requested revision.');
				}
			} finally {
				if (metrics) {
					metrics.stageMs = performance.now() - stageStart;
				}
			}
			if (fixtureLifetime.signal.aborted || view.isDestroyed) {
				return;
			}
			if (view.state.doc !== sourceDoc) {
				throw new Error('The draft changed before the revision switch.');
			}
			const confirmed = await confirmRevision(base.active, target);
			if (fixtureLifetime.signal.aborted) {
				return;
			}
			// After confirmation the old draft is no longer the native current revision.
			mayUnlock = false;
			showStagedRevision(confirmed, staged);
			mayUnlock = true;
			if (prefixEnd !== undefined) {
				if (stagedSwitch === 'viewport-restart') {
					tailResume = { view: staged.view, validTo: prefixEnd, queued: false };
				}
				startViewportTail(staged.view, staged.expected, prefixEnd);
			}
		} catch (error) {
			if (error instanceof UnconfirmedRevision) {
				mayUnlock = false;
			}
			trialError = error instanceof Error ? error.message : String(error);
		} finally {
			discardStage?.();
			discardStage = undefined;
			if (locked && mayUnlock && view && !view.isDestroyed && !fixtureLifetime.signal.aborted) {
				installTrialInput(view);
			}
			trialBusy = !mayUnlock;
		}
	}

	function stageRevision(snapshot: GitTrialState['snapshot']): StagedRevision {
		const initial = manuscriptDocument(snapshot.documents, snapshot.outline);
		const expected = encodeCandidate(initial, snapshot.outline);
		const stage = createTrialStage(initial);
		discardStage = stage.dispose;
		return { expected, ...stage };
	}

	function createTrialStage(initial: Node): Omit<StagedRevision, 'expected'> {
		const host = stageMount;
		if (!host) {
			throw new Error('The layout stage is not mounted.');
		}
		// Measure a real view without exposing the staged content to user input.
		const dispose = createView(id, 'heading', initial, host, viewport);
		try {
			const entry = Editors.getViews(id).find(({ view }) => view.dom.parentElement === host);
			if (!entry) {
				throw new Error('Could not create the layout stage.');
			}
			const { view, viewId } = entry;
			PageObserver.deregister(viewId);
			lockTrialInput(view);
			return { view, dispose };
		} catch (error) {
			dispose();
			throw error;
		}
	}

	function paginateStagedRevision(view: EditorView): void {
		let steps = 0;
		for (const _ of markedLayout.paginateRange(id, view, 0)) {
			steps++;
			if (steps >= trialStepLimit) {
				throw new Error('The requested revision exceeded the trial pagination limit.');
			}
		}
	}

	function paginateViewportPrefix(view: EditorView, metrics?: ScalingMetrics): number {
		const page = view.dom.querySelector('.prosemirror-page');
		if (!page) {
			throw new Error('The staged revision did not render a page.');
		}
		const margin = Number.parseFloat(getComputedStyle(page).marginBlockEnd);
		const pitch = page.getBoundingClientRect().height + margin;
		if (!(pitch > 0) || !(viewport.clientHeight > 0)) {
			throw new Error('The staged revision has invalid viewport geometry.');
		}
		const target = Math.ceil(viewport.clientHeight / pitch);
		const start = performance.now();
		let next = 0;
		let steps = 0;
		for (const index of markedLayout.paginateRange(id, view, 0, target)) {
			steps++;
			if (steps >= trialStepLimit) {
				throw new Error('The first viewport exceeded the trial pagination limit.');
			}
			next = index;
		}
		if (next < Math.min(target, view.state.doc.childCount)) {
			throw new Error('The paginator stopped before the first viewport was ready.');
		}
		if (metrics) {
			metrics.paginationSteps = steps;
			metrics.reflowMs = performance.now() - start;
			metrics.prefixPages = next;
		}
		return next;
	}

	function invalidateTailOnEdit(change: { id: string; event: ProseMirrorEventBusEvent }): void {
		const { event } = change;
		if (
			change.id !== id ||
			event.type !== ProseMirrorEventBusEventType.PreUpdate ||
			!event.tr.docChanged
		) {
			return;
		}
		const tail = pendingTail;
		if (tail?.view === event.view) {
			if (tail.applying) {
				return;
			}
			tail.controller.abort();
		}
		const resume = tailResume;
		if (resume?.view === event.view) {
			const [affected] = markedLayout.getAffectedPageRangeFromTransaction(event.view, event.tr);
			resume.validTo = Math.min(resume.validTo, Math.max(0, affected - 1));
			queueViewportResume(resume);
		}
	}

	function queueViewportResume(resume: ViewportResume): void {
		if (resume.queued) {
			return;
		}
		resume.queued = true;
		// The input handler verifies the accepted draft after dispatch returns.
		queueMicrotask(() => {
			resume.queued = false;
			const { view } = resume;
			if (
				tailResume !== resume ||
				fixtureLifetime.signal.aborted ||
				view.isDestroyed ||
				Editors.get(id)?.view !== view ||
				!view.editable ||
				trialBusy ||
				composition ||
				view.composing
			) {
				return;
			}
			try {
				const expected = verifyCopyCandidate(view.state.doc);
				pendingTail?.controller.abort();
				startViewportTail(view, expected, resume.validTo);
			} catch {
				// An unverified draft must stay untouched. A later verified edit can request layout again.
			}
		});
	}

	function firstViewportPage(view: EditorView): HTMLElement | undefined {
		const page = view.dom.firstElementChild;
		return page instanceof HTMLElement && page.classList.contains('prosemirror-page')
			? page
			: undefined;
	}

	function readViewportPageGeometry(page: HTMLElement): string {
		const style = getComputedStyle(page);
		return [style.width, style.height, style.boxSizing, style.padding, style.borderWidth].join('|');
	}

	function watchViewportPageGeometry(view: EditorView): void {
		if (viewportPasteStage !== 'local' || view.isDestroyed) {
			return;
		}
		const page = firstViewportPage(view);
		if (!page || (observedView === view && observedPage === page)) {
			return;
		}
		pageGeometryObserver ??= new ResizeObserver(() => {
			if (observedView) {
				checkViewportPageGeometry(observedView);
			}
		});
		pageGeometryObserver.disconnect();
		if (observedView !== view) {
			observedView = view;
			observedGeometry = readViewportPageGeometry(page);
		}
		observedPage = page;
		pageGeometryObserver.observe(page);
	}

	function checkViewportPageGeometry(view: EditorView): void {
		if (observedView !== view || view.isDestroyed || Editors.get(id)?.view !== view) {
			return;
		}
		const page = firstViewportPage(view);
		if (!page) {
			return;
		}
		const geometry = readViewportPageGeometry(page);
		if (geometry === observedGeometry) {
			return;
		}
		pendingTail?.controller.abort();
		tailResume = { view, validTo: 0, queued: false };
		if (!view.editable || view.composing || composition) {
			return;
		}
		try {
			const expected = verifyCopyCandidate(view.state.doc);
			observedGeometry = geometry;
			startViewportTail(view, expected, 0, true);
		} catch (error) {
			trialError = error instanceof Error ? error.message : String(error);
		}
	}

	function startViewportTail(
		view: EditorView,
		expected: Node,
		from: number,
		geometryChanged = false,
	): void {
		watchViewportPageGeometry(view);
		const tail: ViewportTail = {
			view,
			controller: new AbortController(),
			applying: false,
			steps: 0,
			longestStepMs: 0,
		};
		const start = performance.now();
		pendingTail = tail;
		if (geometryChanged) {
			geometryReflow = tail;
		}
		const tasks = createTaskService({
			queue: workQueue,
			ownerId: id,
			signal: fixtureLifetime.signal,
		});
		const job = tasks.cooperative({
			key: 'viewport-switch-tail',
			label: 'Paginating the remaining pages',
			priority: 'background',
			signal: tail.controller.signal,
			create: ({ signal }) => paginateViewportTail(tail, expected, from, signal),
		});
		tailResult = job.result.then((outcome) => {
			tasks.dispose();
			if (pendingTail === tail) {
				pendingTail = undefined;
				watchViewportPageGeometry(view);
			}
			if (geometryReflow === tail) {
				geometryReflow = undefined;
			}
			const elapsedMs = performance.now() - start;
			const report: ViewportTailReport = {
				status: outcome.status,
				elapsedMs,
				from,
				steps: tail.steps,
				longestStepMs: tail.longestStepMs,
				...(outcome.status === 'failed' && { error: String(outcome.error) }),
			};
			viewport?.dispatchEvent(
				new CustomEvent('viewport-tail-settled', { detail: report, bubbles: true }),
			);
			return report;
		});
	}

	function* paginateViewportTail(
		tail: ViewportTail,
		expected: Node,
		from: number,
		signal: AbortSignal,
	) {
		const { view } = tail;
		const pages = markedLayout.paginateRange(id, view, from, undefined, signal);
		try {
			while (!signal.aborted) {
				const baseline = view.state;
				if (
					view.isDestroyed ||
					view.composing ||
					Editors.get(id)?.view !== view ||
					baseline.doc !== copyAcceptedDoc
				) {
					throw new Error('The viewport tail no longer owns the verified draft.');
				}
				let done = false;
				const start = performance.now();
				tail.applying = true;
				try {
					const step = pages.next();
					done = !!step.done;
					if (!done) {
						tail.steps++;
						if (tail.steps >= benchmarkStepLimit) {
							throw new Error('The viewport tail exceeded the benchmark step limit.');
						}
					}
					if (view.state.doc !== baseline.doc && !encodeCandidate(view.state.doc).eq(expected)) {
						throw new Error('The viewport tail changed the verified manuscript.');
					}
					if (done) {
						verifyExplicitBreaks(view.state.doc);
						trialLayoutDoc = view.state.doc;
					}
					copyAcceptedDoc = view.state.doc;
					if (tailResume?.view === view) {
						tailResume.validTo = step.value;
					}
				} catch (error) {
					// A failed step is rolled back before another callback can edit the view.
					if (!view.isDestroyed && view.state !== baseline) {
						view.updateState(baseline);
					}
					throw error;
				} finally {
					tail.longestStepMs = Math.max(tail.longestStepMs, performance.now() - start);
					tail.applying = false;
				}
				if (done) {
					return;
				}
				yield;
			}
		} finally {
			pages.return(0);
		}
	}

	async function invokeStagedSwitch(
		kind: 'inspectVisit' | 'visit',
		base: string,
		target: string,
	): Promise<GitTrialState> {
		const metrics = scalingProbe.metrics;
		const start = metrics ? performance.now() : 0;
		const reply = await invoke<GitTrialState>('manuscript_history_trial', {
			request: { kind, base, target },
		});
		if (metrics) {
			const elapsed = performance.now() - start;
			if (kind === 'inspectVisit') {
				metrics.inspectMs = elapsed;
				metrics.inspectNativeMs = reply.nativeMs;
			} else {
				metrics.confirmMs = elapsed;
				metrics.confirmNativeMs = reply.nativeMs;
			}
		}
		return reply;
	}

	async function confirmRevision(base: string, target: string): Promise<GitTrialState> {
		try {
			const confirmed = await invokeStagedSwitch('visit', base, target);
			if (confirmed.active === target) {
				return confirmed;
			}
			throw new Error('The native trial did not confirm the requested revision.');
		} catch (failure) {
			// A lost reply is not proof that the native checkout failed.
			const status = await invoke<GitTrialState>('manuscript_history_trial', {
				request: { kind: 'status' },
			}).catch(() => undefined);
			if (status?.active === target) {
				return status;
			}
			if (status?.active === base) {
				throw failure;
			}
			throw new UnconfirmedRevision();
		}
	}

	function showStagedRevision(confirmed: GitTrialState, staged: StagedRevision): void {
		const { view, expected, dispose } = staged;
		disposeView?.();
		mount.replaceChildren(view.dom);
		disposeView = dispose;
		discardStage = undefined;
		loadTrial(confirmed, false);
		viewport.scrollTop = 0;
		copyExpected = expected;
		copyAcceptedDoc = view.state.doc;
		trialLayoutDoc = view.state.doc;
		installTrialInput(view);
		editorEvents.update({ id, event: { type: ProseMirrorEventBusEventType.SetActiveTab } });
	}

	async function captureBenchmarkRecord(view: EditorView, cooperative: boolean): Promise<void> {
		const baseline = view.state;
		verifyCopyCandidate(baseline.doc);
		const scrollTop = viewport.scrollTop;
		const scrollLeft = viewport.scrollLeft;
		try {
			if (baseline.doc !== trialLayoutDoc) {
				await paginateLockedDraft(view, cooperative);
			}
			verifyExplicitBreaks(view.state.doc);
			captureTrialBodies(view);
			trialLayoutDoc = view.state.doc;
		} catch (error) {
			if (!fixtureLifetime.signal.aborted && !view.isDestroyed && Editors.get(id)?.view === view) {
				restoreCompositionBaseline(view, baseline);
				viewport.scrollTop = scrollTop;
				viewport.scrollLeft = scrollLeft;
			}
			throw error;
		}
	}

	function acceptWorkspaceFormatting(change: {
		id: string;
		event: ProseMirrorEventBusEvent;
	}): void {
		const { event } = change;
		if (
			!inWorkspace ||
			change.id !== id ||
			event.type !== ProseMirrorEventBusEventType.PreUpdate ||
			composition ||
			trialBusy
		) {
			return;
		}
		const { tr } = event;
		if (
			tr.before !== copyAcceptedDoc ||
			!tr.steps.length ||
			!tr.steps.every(
				(step) =>
					(step instanceof AddMarkStep || step instanceof RemoveMarkStep) &&
					(step.mark.type === markerSchema.marks.bold ||
						step.mark.type === markerSchema.marks.italic),
			)
		) {
			return;
		}
		try {
			verifyCopyCandidate(tr.before);
			copyExpected = encodeCandidate(tr.doc);
			copyAcceptedDoc = tr.doc;
		} catch {
			// A formatting transaction we could not verify will fail the next capture.
		}
	}

	function manuscriptDocument(documents = trialDrafts, outline = trialOutline): Node {
		const blocks: Node[] = [];
		for (const [index, body] of documents.entries()) {
			if (index > 0) {
				const nextId = outline[index].id;
				blocks.push(markerSchema.nodes.chapterBoundary.create({ nextId }));
			}
			const page = createPreviewState(decodeChapter(body)).doc.firstChild!;
			page.forEach((block) => blocks.push(markerSchema.nodeFromJSON(block.toJSON())));
		}
		const page = markerSchema.nodes.page.createChecked({ index: 0 }, blocks);
		return markerSchema.nodes.doc.createChecked(null, page);
	}

	function mountChapter(chapter: ChapterId, restored?: string, locked = false) {
		clearManuscriptComposition();
		disposeView?.();
		current = chapter;
		editedMarkedHeading = false;
		reflowChanges = undefined;
		source = restored ?? captures.get(chapter) ?? bodies[chapter];
		const draft = decodeChapter(source);
		const { doc } = createPreviewState(draft);
		const initial = contiguous
			? manuscriptDocument()
			: marked
				? markerSchema.nodeFromJSON(doc.toJSON())
				: doc;
		disposeView = createView(id, chapter, initial, mount, viewport);
		if (inWorkspace) {
			const entry = Editors.get(id);
			if (entry) {
				// This marked view uses the fixture's bounded passes, not the unmarked workspace queue.
				PageObserver.deregister(entry.viewId);
			}
			editorEvents.update({ id, event: { type: ProseMirrorEventBusEventType.SetActiveTab } });
		}
		if (locked) {
			scalingView().setProps({ editable: () => false });
		} else if (gitTrial) {
			installTrialInput(scalingView());
		} else if (marked && repair && chapter === 'heading') {
			Editors.get(id)?.view.setProps({ handleDOMEvents: { beforeinput: replaceJoinedHeading } });
		}
		viewport.scrollTop = 0;
		report = '';
		refusal = '';
		layoutFault = '';
		return { draft, initial };
	}

	function lockTrialInput(view: EditorView): void {
		view.setProps({
			editable: () => false,
			handleDOMEvents: {},
			handleKeyDown: undefined,
			handlePaste: undefined,
			handleDrop: undefined,
		});
	}

	function installTrialInput(view: EditorView): void {
		watchViewportPageGeometry(view);
		view.setProps({
			editable: () => true,
			handleDOMEvents: {
				beforeinput: copyMode ? copyBeforeInput : trialBeforeInput,
				...(manualRepeat && { keyup: finishManualRepeat }),
				...(contiguous && {
					copy: copyOrCutManuscript,
					cut: copyOrCutManuscript,
					compositionstart: beginManuscriptComposition,
					compositionend: finishManuscriptComposition,
				}),
			},
			handleKeyDown: trialHistoryKey,
			handlePaste: contiguous ? pasteManuscript : copyMode ? copyPaste : () => true,
			handleDrop: () => true,
		});
	}

	function open(chapter: ChapterId, restored?: string): void {
		const { draft, initial } = mountChapter(chapter, restored);
		reflowMarkedChapter();
		if (gitTrial) {
			trialLayoutDoc = scalingView().state.doc;
			if (copyMode) {
				copyExpected = contiguous ? encodeCandidate(initial) : draft;
				copyAcceptedDoc = trialLayoutDoc;
			}
		}
	}

	async function openCooperatively(): Promise<void> {
		if (fixtureLifetime.signal.aborted) {
			throw new Error('Cooperative manuscript open was cancelled.');
		}
		copyExpected = undefined;
		copyAcceptedDoc = undefined;
		const { initial } = mountChapter('heading', trialDrafts[trialChapter], true);
		const view = scalingView();
		const expected = encodeCandidate(initial);
		await paginateLockedDraft(view, true);
		if (!encodeCandidate(view.state.doc).eq(expected)) {
			throw new Error('Cooperative pagination changed the authored draft.');
		}
		verifyExplicitBreaks(view.state.doc);
		copyExpected = expected;
		copyAcceptedDoc = view.state.doc;
		trialLayoutDoc = view.state.doc;
		installTrialInput(view);
	}

	async function paginateLockedDraft(
		view: EditorView,
		cooperative: boolean,
		stepLimit = benchmarkStepLimit,
	): Promise<void> {
		const metrics = scalingProbe.metrics;
		if (!metrics) {
			throw new Error('Locked pagination is only available in the scaling benchmark.');
		}
		if (!cooperative) {
			for (const _ of paginateBenchmarkDraft(view, metrics, fixtureLifetime.signal, stepLimit)) {
				// Drain the same bounded iterator without yielding for the control run.
			}
			return;
		}
		const tasks = createTaskService({
			queue: workQueue,
			ownerId: id,
			signal: fixtureLifetime.signal,
		});
		try {
			const job = tasks.cooperative({
				key: 'benchmark-pagination',
				label: 'Paginating generated manuscript',
				priority: 'interactive',
				create: ({ signal }) => paginateBenchmarkDraft(view, metrics, signal, stepLimit),
			});
			const outcome = await job.result;
			if (outcome.status === 'failed') {
				throw outcome.error;
			}
			if (
				outcome.status !== 'completed' ||
				fixtureLifetime.signal.aborted ||
				view.isDestroyed ||
				view.editable ||
				!Editors.getViews(id).some((entry) => entry.view === view)
			) {
				throw new Error('Cooperative manuscript pagination was cancelled.');
			}
		} finally {
			tasks.dispose();
		}
	}

	function* paginateBenchmarkDraft(
		view: EditorView,
		metrics: ScalingMetrics,
		signal: AbortSignal,
		stepLimit: number,
	) {
		const pages = markedLayout.paginateRange(id, view, 0, undefined, signal);
		let lastDoc = view.state.doc;
		try {
			while (!signal.aborted) {
				if (view.isDestroyed || view.editable || view.state.doc !== lastDoc) {
					throw new Error('The locked draft changed during cooperative pagination.');
				}
				const start = performance.now();
				const step = pages.next();
				const elapsed = performance.now() - start;
				metrics.reflowMs += elapsed;
				metrics.longestStepMs = Math.max(metrics.longestStepMs ?? 0, elapsed);
				if (step.done) {
					return;
				}
				metrics.paginationSteps++;
				if (metrics.paginationSteps >= stepLimit) {
					metrics.capReached = true;
					throw new Error('Paginator exceeded the benchmark step limit.');
				}
				lastDoc = view.state.doc;
				yield;
			}
		} finally {
			pages.return(0);
		}
	}

	function verifyExplicitBreaks(doc: Node): void {
		doc.forEach((page, _offset, index) => {
			page.forEach((block, _offset, blockIndex) => {
				if (
					block.type === markerSchema.nodes.pageEnd &&
					(blockIndex !== page.childCount - 1 || index === doc.childCount - 1)
				) {
					throw new Error('An explicit break did not advance to the next page.');
				}
			});
		});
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

	function captureManuscriptBodies(projected: string, outline = trialOutline): Node[] {
		const authored: { type: string; attrs?: { nextId?: string } }[] = JSON.parse(projected);
		const bodies: Node[] = [];
		let blocks: object[] = [];
		for (const block of authored) {
			if (block.type !== 'chapterBoundary') {
				blocks.push(block);
				continue;
			}
			if (block.attrs?.nextId !== outline[bodies.length + 1]?.id) {
				throw new Error('The trial cannot verify the chapter order. No revision was written.');
			}
			bodies.push(decodeVerifiedChapter(JSON.stringify(blocks)));
			blocks = [];
		}
		bodies.push(decodeVerifiedChapter(JSON.stringify(blocks)));
		if (bodies.length !== outline.length) {
			throw new Error(
				'The trial cannot verify a changed chapter boundary. No revision was written.',
			);
		}
		return bodies;
	}

	function encodeCandidate(doc: Node, outline = trialOutline): Node {
		if (layoutFault) {
			throw new Error(layoutFault);
		}
		const projected = marked ? encodeMarkedContent(doc) : encodeAuthoredContent(doc);
		if (!contiguous) {
			return decodeVerifiedChapter(projected);
		}
		const blocks: unknown[] = JSON.parse(projected);
		const candidate = markerSchema.nodeFromJSON({
			type: 'doc',
			content: [{ type: 'page', content: blocks }],
		});
		captureManuscriptBodies(projected, outline);
		return candidate;
	}

	function decodeVerifiedChapter(projected: string): Node {
		const blocks: unknown = JSON.parse(projected);
		const body = decodeChapter(JSON.stringify({ type: 'doc', content: blocks }));
		const normalized = createPreviewState(body).doc;
		if (!normalized.eq(decodeAuthoredContent(projected))) {
			throw new Error('The current project format cannot represent all of this formatting.');
		}
		return body;
	}

	function snapshot(): void {
		const entry = Editors.get(id);
		if (!entry) {
			return;
		}
		captured = '';
		refusal = '';
		try {
			const body = encodeCandidate(entry.view.state.doc);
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

	function requireTrial(): GitTrialState {
		if (!trial || trialError || layoutFault) {
			throw new Error(trialError || layoutFault || 'Git trial did not return a snapshot.');
		}
		return trial;
	}

	function replaceTrialSelection(chapter: number, text: string): void {
		selectTrialChapter(chapter);
		requireTrial();
		const view = Editors.get(id)?.view;
		if (!contiguous) {
			selectAcrossMarkedBoundary();
		}
		if (
			!view ||
			(contiguous
				? view.state.selection.$head.parent.type !== markerSchema.nodes.heading
				: view.state.selection.empty)
		) {
			throw new Error('Expected a selection in the generated heading.');
		}
		view.dom.dispatchEvent(
			new InputEvent('beforeinput', {
				inputType: 'insertText',
				data: text,
				bubbles: true,
				cancelable: true,
			}),
		);
	}

	function verifyContinuousChapters(
		snapshot: GitTrialState['snapshot'],
		expected: [string, string],
	): void {
		const view = Editors.get(id)?.view;
		if (
			!view ||
			!view.dom.isConnected ||
			mount.querySelectorAll('.ProseMirror[contenteditable="true"]').length !== 1
		) {
			throw new Error('Expected both chapters to be in one mounted editable view.');
		}
		const document = encodeCandidate(view.state.doc);
		const chapters = captureManuscriptBodies(encodeMarkedContent(document));
		if (chapters.length !== expected.length) {
			throw new Error('The continuous editor did not restore both generated chapters.');
		}
		const headings = [longText, longText.replaceAll('empty road', 'empty quay')];
		const tails = ['After the explicit break.', 'Chapter two after the explicit break.'];
		for (const [index, body] of chapters.entries()) {
			const wanted = decodeChapter(
				encodeBody([
					heading(expected[index] + headings[index]),
					{ type: 'pageEnd' },
					paragraph(tails[index], 'italic'),
				]),
			);
			if (!body.eq(wanted) || !body.eq(decodeChapter(snapshot.documents[index]))) {
				throw new Error(
					`The continuous editor did not restore the exact body of Chapter ${index + 1}.`,
				);
			}
		}
	}

	function verifyMountedChapters(expected: [string, string]): void {
		const snapshot = requireTrial().snapshot;
		if (contiguous) {
			verifyContinuousChapters(snapshot, expected);
			return;
		}
		for (const chapter of [0, 1] as const) {
			selectTrialChapter(chapter);
			requireTrial();
			const view = Editors.get(id)?.view;
			if (!view) {
				throw new Error('The restored chapter was not mounted.');
			}
			const body = encodeCandidate(view.state.doc);
			const heading = body.firstChild?.textContent ?? '';
			const edits = heading.match(/[XYZ]/g)?.join('') ?? '';
			if (
				edits !== expected[chapter] ||
				body.child(1).type.name !== 'pageEnd' ||
				!body.eq(decodeChapter(snapshot.documents[chapter]))
			) {
				throw new Error(
					`Chapter ${chapter + 1} did not restore the expected edit and explicit break.`,
				);
			}
		}
	}

	async function visitCheckRevision(id: string): Promise<void> {
		if (!restartGraph) {
			await runTrial('visit', id);
			return;
		}
		await restartGraph.verify(requireTrial());
		await restartGraph.visit(id);
		const current = requireTrial();
		if (current.active !== id) {
			throw new Error('The graph did not open the selected revision.');
		}
		await restartGraph.verify(current);
	}

	async function prepareBranches(): Promise<void> {
		const a = requireTrial();
		replaceTrialSelection(0, 'X');
		replaceTrialSelection(1, 'Y');
		trialTitle = 'Outline B';
		if (checkCopy || restartGraph) {
			trialOutline[1].title = 'Renamed chapter in B';
		}
		await runTrial('record');
		const b = requireTrial();
		if (b.parent !== a.active) {
			throw new Error('B must be one revision of both changes.');
		}
		verifyMountedChapters(['X', 'Y']);
		await runTrial('undo');
		if (requireTrial().active !== a.active || trialTitle !== a.snapshot.title) {
			throw new Error('Undo did not restore the original outline and chapters together.');
		}
		verifyMountedChapters(['', '']);
		replaceTrialSelection(1, 'Z');
		trialTitle = 'Outline C';
		if (checkCopy) {
			moveTrialChapter(-1);
		}
		await runTrial('record');
		const c = requireTrial();
		if (c.parent !== a.active || c.active === b.active) {
			throw new Error('C must be a separate child of A.');
		}
		await visitCheckRevision(b.active);
		await runTrial('save');
		await visitCheckRevision(c.active);
		const state = requireTrial();
		if (state.saved !== b.active || state.active !== c.active) {
			throw new Error('Visiting C moved the saved pointer away from B.');
		}
	}

	async function verifyReopen(): Promise<void> {
		const state = requireTrial();
		const a = state.revisions.find(({ title }) => title === 'First chapter');
		const b = state.revisions.find(({ title }) => title === 'Outline B');
		const c = state.revisions.find(({ title }) => title === 'Outline C');
		if (
			!a ||
			!b ||
			!c ||
			a.parent !== null ||
			b.parent !== a.id ||
			c.parent !== a.id ||
			state.active !== b.id ||
			state.saved !== b.id ||
			state.revisions.length !== 3
		) {
			throw new Error('Open did not restore saved B with both retained paths to A.');
		}
		verifyMountedChapters(['X', 'Y']);
		if ((checkCopy || restartGraph) && state.snapshot.outline[1].title !== 'Renamed chapter in B') {
			throw new Error('Save and reopen did not restore the copied outline title.');
		}
		await visitCheckRevision(a.id);
		verifyMountedChapters(['', '']);
		await visitCheckRevision(c.id);
		verifyMountedChapters(checkCopy ? ['Z', ''] : ['', 'Z']);
		await visitCheckRevision(b.id);
		verifyMountedChapters(['X', 'Y']);
		if (requireTrial().saved !== b.id) {
			throw new Error('Visiting retained revisions changed the saved pointer.');
		}
	}

	async function checkPackagedPaste(): Promise<void> {
		const chapter = 2;
		selectTrialChapter(chapter);
		const baseline = requireTrial();
		const view = Editors.get(id)?.view;
		const paragraphs = Array.from(view?.dom.querySelectorAll('p') ?? []);
		const first = paragraphs.find((node) => node.textContent?.startsWith('First paragraph.'));
		const second = paragraphs.find((node) => node.textContent?.startsWith('Second paragraph.'));
		if (
			!view ||
			!first?.firstChild ||
			!second?.firstChild ||
			first.parentElement === second.parentElement
		) {
			throw new Error('Expected the paste check to start with paragraphs on different pages.');
		}
		view.focus();
		const anchor = view.posAtDOM(second.firstChild, 18);
		const head = view.posAtDOM(first.firstChild, 17);
		view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, anchor, head)));
		view.pasteHTML(
			'<p><strong>Harbor order</strong> stays.</p><p><em>Keep the map</em> nearby.</p>',
		);
		requireTrial();
		await runTrial('record');
		const pasted = requireTrial();
		const document = decodeChapter(pasted.snapshot.documents[chapter]);
		const expected = decodeChapter(
			JSON.stringify({
				type: 'doc',
				content: [
					{
						type: 'paragraph',
						content: [
							{ type: 'text', text: 'First paragraph. ' },
							{ type: 'text', text: 'Harbor order', marks: [{ type: 'bold' }] },
							{ type: 'text', text: ' stays.' },
						],
					},
					{
						type: 'paragraph',
						content: [
							{ type: 'text', text: 'Keep the map', marks: [{ type: 'italic' }] },
							{ type: 'text', text: ' nearby.The ferry returned.' },
						],
					},
					{ type: 'pageEnd' },
					{ type: 'paragraph', content: [{ type: 'text', text: 'After the explicit break.' }] },
				],
			}),
		);
		if (!document.eq(expected) || pasted.parent !== baseline.active) {
			throw new Error('The recorded paste did not match the expected authored chapter.');
		}
		await runTrial('undo');
		if (requireTrial().snapshot.documents[chapter] !== baseline.snapshot.documents[chapter]) {
			throw new Error('Undo did not restore the pre-paste chapter.');
		}
		await runTrial('visit', pasted.active);
		await runTrial('save');
		await runTrial('visit', baseline.active);
		await runTrial('reopen');
		const reopened = requireTrial();
		const reopenedView = Editors.get(id)?.view;
		if (
			reopened.active !== pasted.active ||
			reopened.revisions.length !== 4 ||
			!reopenedView ||
			!encodeCandidate(reopenedView.state.doc).eq(expected)
		) {
			throw new Error('Reopen did not restore the verified paste and retained revisions.');
		}
	}

	async function checkPackagedTrial(): Promise<void> {
		const regularCheck = inWorkspace
			? 'git-history-workspace-check'
			: checkCopy
				? 'git-history-copy-check'
				: 'git-history-trial-check';
		const restartPrefix = inWorkspace ? 'git-history-workspace-restart' : 'git-history-restart';
		const strategy = restartPhase ? `${restartPrefix}-${restartPhase}` : regularCheck;
		try {
			if (restartPhase !== 'read') {
				await prepareBranches();
			}
			if (!restartPhase) {
				await runTrial('reopen');
			}
			if (restartPhase !== 'write') {
				await verifyReopen();
			}
			if (checkCopy) {
				await checkPackagedPaste();
			}
			const { active, saved, processId, revisions } = requireTrial();
			await invoke('manuscript_benchmark_finish', {
				report: {
					strategy,
					active,
					saved,
					processId,
					retainedRevisions: revisions.map(({ id }) => id),
					...(restartGraph && { graphVerified: true }),
				},
			});
		} catch (error) {
			const detail = error instanceof Error ? error.message : String(error);
			await invoke('manuscript_benchmark_finish', { report: { strategy, error: detail } });
		}
	}

	function scalingView(): EditorView {
		const view = Editors.get(id)?.view;
		if (!view) {
			throw new Error('The scaling workspace did not mount an editor.');
		}
		return view;
	}

	function verifyScalingBodies(documents: string[], allowRefusal = false): void {
		if (layoutFault || (trialError && !allowRefusal)) {
			throw new Error(layoutFault || trialError);
		}
		const view = scalingView();
		const bodies = captureManuscriptBodies(encodeMarkedContent(view.state.doc));
		if (
			bodies.length !== documents.length ||
			!bodies.every((body, index) => body.eq(decodeChapter(documents[index])))
		) {
			throw new Error('The mounted editor does not match the expected chapter bodies.');
		}
	}

	async function startTrial(): Promise<void> {
		await tick();
		await document.fonts.ready;
		if (chooseCopy) {
			return;
		}
		if (manualRepeat || manualClipboard) {
			await scalingProbe.measure('open', () => runTrial('status'));
			const view = Editors.get(id)?.view;
			if (!trialError && view?.editable) {
				tailResume = { view, validTo: view.state.doc.childCount, queued: false };
				manualRepeatStatus = 'Choose a key to place the caret beside an automatic page boundary.';
				manualClipboardStatus = 'Select the sample text to begin the clipboard check.';
			}
			return;
		}
		if (scalingChapters && scalingJump && restartGraph) {
			await runWorkspaceScaling(
				scalingChapters,
				{
					viewport,
					open: () => runTrial('status'),
					record: () => runTrial('record'),
					visit: restartGraph.visit,
					jump: scalingJump,
					view: scalingView,
					read: () => {
						if (!trial) {
							throw new Error(trialError || 'The benchmark did not receive a snapshot.');
						}
						// A capped layout still has a loaded snapshot for corpus reporting.
						return trial;
					},
					verify: verifyScalingBodies,
					verifyGraph: restartGraph.verify,
					tail: () => tailResult,
					fault: () => layoutFault || trialError,
				},
				scalingProbe,
				cooperativeOpen,
				recordMode,
				stagedSwitch,
			);
			return;
		}
		await runTrial('status');
		if (checkTrial) {
			await checkPackagedTrial();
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
		if (scalingChapters && stagedSwitch === 'viewport-restart') {
			const params = new URLSearchParams(window.location.search);
			const profile = params.get('profilePaste');
			const pasteStage = params.get('pasteStage');
			viewportPasteStage =
				pasteStage === 'through-break' || pasteStage === 'local' ? pasteStage : undefined;
			viewportPasteProfiling =
				profile === 'breakdown' || profile === 'trace'
					? profile
					: profile === '1'
						? 'phases'
						: undefined;
		}
		if (gitTrial) {
			width = 250;
			void startTrial();
		} else {
			open('first');
		}
		const removeTab = inWorkspace ? TabState.create('git-history-trial', id) : undefined;
		const stop = editorEvents.subscribe(recordReflow);
		const stopTail = viewportFirst ? editorEvents.subscribe(invalidateTailOnEdit) : undefined;
		const stopFormatting = inWorkspace
			? editorEvents.subscribe(acceptWorkspaceFormatting)
			: undefined;
		return () => {
			fixtureLifetime.abort();
			pageGeometryObserver?.disconnect();
			discardStage?.();
			stopTail?.();
			stop();
			stopFormatting?.();
			removeTab?.();
			clearManuscriptComposition();
			disposeView?.();
		};
	});
</script>

{#snippet content()}
	{#if gitTrial}
		<div class="trial-controls">
			<h1>{copyMode ? 'Git project copy trial' : 'Git project history trial'}</h1>
			<p>
				Record one snapshot for chapter and outline changes. Save marks the current revision without
				removing alternates.
			</p>
			{#if manualRepeat}
				<button disabled={!trial || trialBusy} onclick={() => armManualRepeat('backspace')}
					>Prepare Backspace</button
				>
				<button disabled={!trial || trialBusy} onclick={() => armManualRepeat('delete')}
					>Prepare Forward Delete</button
				>
				<p role="status" data-testid="manual-repeat-status">{manualRepeatStatus}</p>
			{:else if manualClipboard}
				<button disabled={!trial || trialBusy} onclick={() => selectManualClipboardRange('page')}
					>Select across automatic page boundary</button
				>
				<button disabled={!trial || trialBusy} onclick={() => selectManualClipboardRange('chapter')}
					>Select across chapter divider</button
				>
				<p role="status" data-testid="manual-clipboard-status">{manualClipboardStatus}</p>
			{:else if copyMode}<p>
					Only the saved revision is copied. The original stays untouched. Closing the window
					deletes the trial copy.
				</p>{/if}
			{#if chooseCopy && !trial}
				<button disabled={trialBusy} onclick={openProjectCopy}>Choose saved WIDE project…</button>
			{/if}
			<label
				>Outline title <input
					bind:value={trialTitle}
					disabled={!trial || trialBusy}
					oninput={() => pendingTail?.controller.abort()}
				/></label
			>
			{#if !inWorkspace}
				<nav aria-label="Chapter outline">
					{#each trialOutline as chapter, index (chapter.id)}
						<button
							disabled={trialBusy || trialChapter === index}
							onclick={() => selectTrialChapter(index)}>{chapter.title}</button
						>
					{/each}
				</nav>
			{/if}
			{#if copyMode && !contiguous && trialOutline[trialChapter]}
				<label
					>Chapter title <input
						bind:value={trialOutline[trialChapter].title}
						disabled={trialBusy}
					/></label
				>
				<button disabled={trialBusy || trialChapter === 0} onclick={() => moveTrialChapter(-1)}
					>Move chapter up</button
				>
				<button
					disabled={trialBusy || trialChapter === trialOutline.length - 1}
					onclick={() => moveTrialChapter(1)}>Move chapter down</button
				>
			{/if}
			{#if !contiguous}
				<button disabled={!trial || trialBusy} onclick={selectAcrossMarkedBoundary}
					>Select across marked boundary</button
				>
			{/if}
			<button disabled={!trial || trialBusy} onclick={() => runTrial('record')}
				>Record revision</button
			>
			<button disabled={!trial?.parent || trialBusy} onclick={() => runTrial('undo')}
				>Undo revision</button
			>
			<button disabled={!trial || trialBusy} onclick={() => runTrial('save')}>Save revision</button>
			<button disabled={!trial || trialBusy} onclick={() => runTrial('reopen')}
				>Reopen saved revision</button
			>
			{#if trial}
				<p data-testid="git-trial-current">
					Current: {trial.active.slice(0, 8)} · Saved: {trial.saved.slice(0, 8)}
				</p>
				{#if !inWorkspace}
					<GitTrialRevisionTree
						revisions={trial.revisions}
						active={trial.active}
						saved={trial.saved}
						busy={trialBusy}
						onVisit={visitRevision}
					/>
				{/if}
			{/if}
			{#if composition}<p role="status">Text composition in progress.</p>{/if}
			{#if trialError || layoutFault}<p role="alert">{trialError || layoutFault}</p>{/if}
		</div>
	{:else}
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
	{/if}
	<div
		class="viewport"
		data-testid="project-page-viewport"
		style:--fixture-width={`${width}px`}
		bind:this={viewport}
	>
		<div data-testid="git-editable-chapter" bind:this={mount}></div>
		{#if verifiedWorkspace}
			<div class="revision-stage" aria-hidden="true" inert bind:this={stageMount}></div>
		{/if}
		{#if nextChapterSource}
			<div class="next-preview" aria-label="Next chapter preview">
				<button disabled={trialBusy} onclick={() => selectTrialChapter(trialChapter + 1)}
					>Edit {trialOutline[trialChapter + 1]?.title}</button
				>
				<div bind:this={previewMount}></div>
				{#if previewError}<p role="alert">{previewError}</p>{/if}
			</div>
		{/if}
	</div>
{/snippet}

{#if inWorkspace}
	<div class="trial-main">{@render content()}</div>
{:else}
	{@render content()}
{/if}

<style>
	.trial-main {
		display: flex;
		flex-direction: column;
		min-block-size: 0;
		min-inline-size: 0;
		flex: 1;
	}
	.trial-main .trial-controls {
		padding: 0.5rem;
		max-block-size: min(30%, 8rem);
		overflow: auto;
	}
	.trial-main .trial-controls h1,
	.trial-main .trial-controls p {
		margin-block: 0.25rem;
	}
	.trial-main .viewport {
		flex: 1;
		min-block-size: 0;
		height: auto;
		padding-inline: 0.5rem;
	}
	.trial-main .viewport :global(.ProseMirror) {
		padding: 0;
		border: 0;
	}
	.revision-stage {
		position: fixed;
		visibility: hidden;
	}
	.next-preview :global(.prosemirror-page:not(:first-child)) {
		display: none;
	}
	.viewport {
		height: 880px;
		overflow: auto;
	}
	.viewport :global(.ProseMirror) {
		/* Keep measured wrapping independent of fixture stylesheet load order. */
		white-space: break-spaces;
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
