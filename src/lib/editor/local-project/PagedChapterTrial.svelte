<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import type { Node, Slice } from 'prosemirror-model';
	import { Plugin, PluginKey, TextSelection, Selection, type Transaction } from 'prosemirror-state';
	import { closeHistory, isHistoryTransaction } from 'prosemirror-history';
	import { ReplaceStep, Transform, type AttrStep } from 'prosemirror-transform';
	import type { EditorView } from 'prosemirror-view';
	import 'prosemirror-view/style/prosemirror.css';
	import type { OutlinePosition } from './outline/project-outline.svelte';
	import { createView } from '../prosemirror/view/editor';
	import { PAGINATION_TRANSACTION_META_KEY } from '../prosemirror/view/constants';
	import Editors from '../prosemirror/prose-mirror-editor.svelte';
	import {
		createPagedChapterWindow,
		selectionContainsPagePlaceholder,
	} from './paged-chapter-window';
	import {
		captureEndpoint,
		matchRevisionEndpoint,
		matchRevisionCaret,
		nearestRevisionCaret,
		paragraphSplitOffset,
		restoreEndpoint,
		sameCaret,
		type AuthoredEndpoint,
		type AuthoredSelection,
		type HistoryCaret,
	} from './paged-chapter-endpoints';
	import {
		PageLayoutManager,
		PageLayoutMetaTransactionType,
	} from '../state/pagination/page-layout.svelte';
	import { PageObserver } from '../state/pagination/page-observer.svelte';
	import proseMirrorEventBus, { ProseMirrorEventBusEventType } from '../state/event-bus.svelte';
	import { workQueue } from '../state/work-queue.svelte';
	import { PageQueue } from '$lib/components/pagination/queue.svelte';
	import {
		appendPagedChapter,
		prependPagedChapter,
		chapterPaginationProvenance,
		copyPagedSelection,
		pagedChapterAt,
		pagedChapterDestination,
		joinAuthoredChapters,
		mergeAtPagedChapterBoundary,
		paginateChapterFrom,
		preparePagedChapterCut,
		preparePagedChapterPaste,
		preparePagedChapterTextReplacement,
		createPagedManuscriptReader,
		verifiesPagedChapterRangeHistory,
		repairConsumedContinuation,
		repairPagedChapterRangeHistory,
		repairPagedParagraphHistory,
		splitPagedContinuation,
		type PagedChapterWindow,
	} from './paged-chapter-model';

	type Neighbor = {
		id: string;
		read: () => Promise<Node | null>;
		canAdmit: () => boolean;
		onLoaded: (doc: Node) => void;
		onChange: (doc: Node | undefined, precedingId?: string) => void;
	};

	type ChapterPair = { left: string; right: string };
	type ChapterRange = ChapterPair & { retired: ReadonlySet<string> };
	type Projection = ReadonlyMap<string, Node>;
	type Direction = 'before' | 'after';
	const BACKWARD_LOAD_EDGE_PX = 24;
	type NeighborRequest = { target: Neighbor; direction: Direction };
	type Admission = NeighborRequest & { body: Node };

	const {
		chapterId,
		doc,
		title,
		onOpeningChange,
		onComposition,
		onCurrentChapter,
		onOutlinePosition,
		hideTrialLabel = false,
		adjacentChapter,
		gitHistory = false,
		boundedPages = false,
		historyNavigationLocked = false,
		onHistoryBoundary,
		onHistoryEdit,
		onAuthoredUpdate,
		onHistoryShortcut,
		onManuscriptBoundary,
	}: {
		chapterId: string;
		doc: Node;
		title: string;
		onOpeningChange: (doc: Node | undefined, precedingId?: string) => void;
		onComposition: (active: boolean, teardown?: boolean) => void;
		onCurrentChapter?: (id: string) => void;
		onOutlinePosition?: (position: OutlinePosition) => void;
		hideTrialLabel?: boolean;
		adjacentChapter?: (referenceId: string, direction: Direction) => Neighbor | undefined;
		gitHistory?: boolean;
		boundedPages?: boolean;
		historyNavigationLocked?: boolean;
		onHistoryBoundary?: () => void;
		onHistoryEdit?: (caret: HistoryCaret) => void;
		onAuthoredUpdate?: () => void;
		onHistoryShortcut?: (direction: 'undo' | 'redo') => void;
		onManuscriptBoundary?: (edge: 'start' | 'end') => void;
	} = $props();
	let host: HTMLDivElement;
	let viewport: HTMLDivElement;
	let issue = $state('');
	let layoutViewId = $state<string>();
	let preparingEnd = $state<'visible' | 'hidden'>();
	let endRequest: { viewId: string; top: number; release: () => void } | undefined;
	let endFrame = 0;
	const layoutCatchingUp = $derived(
		layoutViewId !== undefined && PageQueue.isCatchingUpInline(layoutViewId),
	);
	let neighborStatus = $state<'idle' | 'loading' | 'failed'>('idle');
	let neighborDirection = $state<Direction>('after');
	let retryNeighbor: (() => void) | undefined;
	let navigate: ((id: string) => boolean) | undefined;
	let navigateBoundary: ((edge: 'start' | 'end', newlyOpened: boolean) => void) | undefined;
	let readLoadedIds: (() => readonly string[]) | undefined;
	let readSelection: (() => AuthoredSelection | undefined) | undefined;
	let restoreSelection:
		| ((saved?: AuthoredSelection, from?: AuthoredEndpoint, to?: AuthoredEndpoint) => boolean)
		| undefined;
	let updateNeighborLock = $state.raw<((locked: boolean) => void) | undefined>();

	export function navigateChapter(id: string): boolean {
		return navigate?.(id) ?? false;
	}

	export function navigateToBoundary(edge: 'start' | 'end', newlyOpened = false): void {
		navigateBoundary?.(edge, newlyOpened);
	}

	export function captureRevisionSelection(): AuthoredSelection | undefined {
		return readSelection?.();
	}

	export function restoreRevisionSelection(
		saved?: AuthoredSelection,
		from?: AuthoredEndpoint,
		to?: AuthoredEndpoint,
	): boolean {
		return restoreSelection?.(saved, from, to) ?? false;
	}

	export function loadedChapterIds(): readonly string[] {
		return readLoadedIds?.() ?? [];
	}

	$effect(() => {
		const locked = historyNavigationLocked;
		const update = updateNeighborLock;
		untrack(() => update?.(locked));
	});

	function cancelEndJump(): void {
		if (!endRequest) {
			return;
		}
		endRequest.release();
		endRequest = undefined;
		preparingEnd = undefined;
		viewport.style.removeProperty('overflow-anchor');
		cancelAnimationFrame(endFrame);
		endFrame = 0;
	}

	$effect(() => {
		if (
			preparingEnd &&
			PageQueue.jobs.some((job) => job.viewId === layoutViewId && job.handle.status === 'failed')
		) {
			cancelEndJump();
			issue = 'Could not finish laying out the last page.';
		}
	});

	onMount(() => {
		const ownsGitHistory = gitHistory;
		const id = `project-paged-chapter:${crypto.randomUUID()}`;
		const provenance = chapterPaginationProvenance();
		const pageWindow =
			ownsGitHistory && boundedPages ? createPagedChapterWindow(viewport, provenance) : undefined;
		const layout = pageWindow?.layout ?? new PageLayoutManager(provenance);
		const readPagedManuscript = createPagedManuscriptReader();
		const adjacent = adjacentChapter;
		const admissionKey = new PluginKey('paged-chapter-admission');
		const mergeKey = new PluginKey('paged-chapter-merge');
		const rangeEdits = new WeakMap<Transaction, { range: ChapterRange; expected: Node }>();
		const continuationSplits = new WeakSet<Transaction>();
		const typingSplits = new WeakSet<Node>();
		const historyEdits = new WeakSet<Node>();
		let verified: Projection = new Map([[chapterId, doc]]);
		const admitted = new Map<string, Neighbor>();
		const knownOrder = [chapterId];
		let waiting: Admission | undefined;
		let activeRead: { request: NeighborRequest } | undefined;
		let interruptedDirection: Direction | undefined;
		let neighborsLocked = historyNavigationLocked;
		let failedRequest: NeighborRequest | undefined;
		let outlineDestination: NeighborRequest | undefined;
		let pauseAtForwardEdge = false;
		let neighborFrame = 0;
		let retainedAnchor:
			| { chapter: string; top: number; kind: 'prepend' | 'outline'; alignedTop?: number }
			| undefined;

		let anchorFrame = 0;
		let anchorComplete = false;
		let alive = true;
		const projections = new WeakMap<Node, Projection>();
		const historyRepairs = new WeakMap<
			Transaction,
			{ steps: readonly AttrStep[]; projection: Projection }
		>();
		let layoutStopped = false;
		let compositionFrame = 0;
		let composing = false;
		let currentChapter = chapterId;

		function requestOutlineChapter(requested: string): boolean {
			clearNavigationAnchor();
			outlineDestination = undefined;
			if (verified.has(requested)) {
				return jumpToLoadedChapter(requested);
			}
			const request = [neighborAt('after'), neighborAt('before')].find(
				(entry) => entry?.target.id === requested,
			);
			if (!request) {
				return false;
			}
			if (historyNavigationLocked) {
				outlineDestination = request;
				return true;
			}
			const view = Editors.get(id)?.view;
			if (view && !composing && !view.composing && canAdmit(request)) {
				outlineDestination = request;
				void loadNeighbor(request);
			}
			return true;
		}

		function jumpToLoadedChapter(target: string): boolean {
			if (!verified.has(target)) {
				return false;
			}
			const entry = Editors.get(id);
			if (!entry || !alive || composing || entry.view.composing) {
				return true;
			}
			const { view, viewId } = entry;
			const destination = pagedChapterDestination(view.state.doc, firstId(), target);
			if (!destination) {
				return true;
			}
			clearRetainedAnchor();
			if (destination.text !== undefined) {
				const selection = TextSelection.create(view.state.doc, destination.text);
				const jump = view.state.tr.setSelection(selection).setMeta('addToHistory', false);
				// ProseMirror skips scrolling when the browser selection is outside the editor.
				view.focus();
				view.dispatch(pageWindow ? jump : jump.scrollIntoView());
			}
			// Setting the selection can replace a page placeholder with a rendered page.
			const page = view.nodeDOM(destination.page);
			if (!(page instanceof HTMLElement)) {
				return true;
			}
			// Keep the opening aligned when earlier pages split after the reveal.
			const progress = PageObserver.map[viewId];
			const pending = !!progress && progress.paginatedTo <= Number(page.dataset.index);
			if (pageWindow) {
				startRetainedAnchor(page, target, 'outline');
				anchorComplete = !pending;
				alignOutlinePage(page);
				scheduleAnchorRestore(view);
			} else {
				if (destination.text === undefined) {
					page.scrollIntoView({ block: 'start', inline: 'nearest' });
				}
				if (adjacent && pending) {
					startRetainedAnchor(page, target, 'outline');
				}
			}
			return true;
		}

		function jumpToBoundary(edge: 'start' | 'end', newlyOpened: boolean): void {
			const entry = Editors.get(id);
			if (!entry || !alive || composing || entry.view.composing) {
				return;
			}
			const conceal = newlyOpened || preparingEnd === 'hidden';
			clearNavigationAnchor();
			clearRetainedAnchor();
			const { view, viewId } = entry;
			if (edge === 'start') {
				pauseAtForwardEdge = true;
				const start = Selection.atStart(view.state.doc);
				view.focus();
				view.dispatch(view.state.tr.setSelection(start).setMeta('addToHistory', false));
				viewport.scrollTop = 0;
				return;
			}
			const progress = PageObserver.map[viewId];
			if (!progress || progress.paginatedTo >= view.state.doc.childCount) {
				revealManuscriptEnd(view);
				return;
			}
			const release = PageObserver.requestEnd(viewId);
			if (release) {
				view.focus();
				endRequest = { viewId, top: viewport.scrollTop, release };
				preparingEnd = conceal ? 'hidden' : 'visible';
				viewport.style.overflowAnchor = 'none';
			}
		}

		function revealManuscriptEnd(view: EditorView): void {
			const end = Selection.atEnd(view.state.doc);
			view.focus();
			view.dispatch(
				view.state.tr.setSelection(end).setMeta('addToHistory', false).scrollIntoView(),
			);
		}

		function finishEndJump(view: EditorView): void {
			const request = endRequest;
			if (!request || endFrame) {
				return;
			}
			endFrame = requestAnimationFrame(() => {
				endFrame = 0;
				const progress = PageObserver.map[request.viewId];
				if (
					endRequest === request &&
					progress &&
					progress.paginatedTo >= view.state.doc.childCount
				) {
					cancelEndJump();
					revealManuscriptEnd(view);
				}
			});
		}

		function captureCurrentSelection(): AuthoredSelection | undefined {
			const selection = Editors.get(id)?.view.state.selection;
			if (!(selection instanceof TextSelection)) {
				return;
			}
			const anchor = captureEndpoint(selection.$anchor);
			const head = captureEndpoint(selection.$head);
			if (anchor && head) {
				return {
					anchor,
					head,
					bodies: verified,
					direction: Math.sign(selection.anchor - selection.head),
				};
			}
		}

		function restoreMatchedSelection(
			saved?: AuthoredSelection,
			fromBookmark?: AuthoredEndpoint,
			toBookmark?: AuthoredEndpoint,
		): boolean {
			const view = Editors.get(id)?.view;
			if (!view || !alive || composing || view.composing) {
				return false;
			}
			const { doc } = view.state;
			function reveal(from: number, to = from): boolean {
				if (!view) {
					return false;
				}
				view.focus();
				const selection = TextSelection.create(doc, from, to);
				view.dispatch(
					view.state.tr.setSelection(selection).setMeta('addToHistory', false).scrollIntoView(),
				);
				return true;
			}
			const bookmarked = toBookmark && restoreEndpoint(doc, toBookmark);
			if (
				bookmarked !== undefined &&
				(!saved || (saved.direction === 0 && fromBookmark && sameCaret(saved.head, fromBookmark)))
			) {
				return reveal(bookmarked);
			}
			if (saved) {
				const match = saved.direction === 0 ? matchRevisionCaret : matchRevisionEndpoint;
				const anchor = match(saved.anchor, saved.bodies, verified);
				const head = saved.direction === 0 ? anchor : match(saved.head, saved.bodies, verified);
				const from = anchor && restoreEndpoint(doc, anchor);
				const to = head && restoreEndpoint(doc, head);

				if (from !== undefined && to !== undefined && Math.sign(from - to) === saved.direction) {
					return reveal(from, to);
				}
			}
			if (bookmarked !== undefined) {
				return reveal(bookmarked);
			}
			const nearby = saved && nearestRevisionCaret(saved.head, saved.bodies, verified);

			const position = nearby && restoreEndpoint(doc, nearby);
			return position !== undefined && reveal(position);
		}

		function settleComposition(view: EditorView): void {
			if (view.composing) {
				compositionFrame = requestAnimationFrame(() => settleComposition(view));
				return;
			}
			composing = false;
			onComposition(false);
			admitNeighbor();
		}

		function stopLayout(): void {
			cancelEndJump();
			clearRetainedAnchor();
			const entry = Editors.get(id);
			if (entry) {
				PageObserver.deregister(entry.viewId);
				workQueue.cancelView(entry.viewId);
			}
			layoutStopped = true;
		}

		function firstId(): string {
			return verified.keys().next().value ?? chapterId;
		}

		function neighborAt(direction: Direction): NeighborRequest | undefined {
			const reference = direction === 'before' ? firstId() : [...verified.keys()].at(-1);
			const target = reference === undefined ? undefined : adjacent?.(reference, direction);
			return target ? { target, direction } : undefined;
		}

		function canAdmit(request: NeighborRequest): boolean {
			return (
				alive &&
				!historyNavigationLocked &&
				request.target.canAdmit() &&
				neighborAt(request.direction)?.target.id === request.target.id
			);
		}

		function finishRead(request: NeighborRequest, succeeded: boolean): void {
			failedRequest = succeeded ? undefined : request;
			neighborStatus = succeeded ? 'idle' : 'failed';
			if (outlineDestination && outlineDestination.target.id !== request.target.id) {
				void loadNeighbor(outlineDestination);
			}
		}

		function contentTop(page: HTMLElement): number {
			return (
				page.getBoundingClientRect().top - viewport.getBoundingClientRect().top + viewport.scrollTop
			);
		}

		function startRetainedAnchor(
			page: HTMLElement,
			chapter: string,
			kind: 'prepend' | 'outline',
		): void {
			clearRetainedAnchor();
			retainedAnchor = { chapter, top: contentTop(page), kind };
			anchorComplete = false;
			viewport.style.overflowAnchor = 'none';
		}

		function clearNavigationAnchor(): void {
			cancelEndJump();
			if (retainedAnchor && retainedAnchor.kind !== 'prepend') {
				clearRetainedAnchor();
			}
		}

		function clearRetainedAnchor(): void {
			if (!retainedAnchor) {
				return;
			}
			retainedAnchor = undefined;
			viewport.style.removeProperty('overflow-anchor');
			cancelAnimationFrame(anchorFrame);
			anchorFrame = 0;
		}

		function retainedPage(view: EditorView): HTMLElement | null {
			if (!retainedAnchor) {
				return null;
			}

			const chapter = CSS.escape(retainedAnchor.chapter);
			return view.dom.querySelector<HTMLElement>(`[data-chapter-start="${chapter}"]`);
		}

		function alignOutlinePage(page: HTMLElement): void {
			const gutter = parseFloat(getComputedStyle(host).paddingBlockStart);
			viewport.scrollTop = contentTop(page) - gutter;
			if (retainedAnchor?.kind === 'outline') {
				retainedAnchor.alignedTop = viewport.scrollTop;
			}
		}

		function restoreRetainedAnchor(view: EditorView): void {
			if (!retainedAnchor) {
				return;
			}
			if (pageWindow && retainedAnchor.alignedTop !== undefined) {
				// A native scrollbar drag need not send a pointer or wheel event to the editor.
				const scrollLimit = viewport.scrollHeight - viewport.clientHeight;
				const expected = Math.min(retainedAnchor.alignedTop, scrollLimit);
				if (Math.abs(viewport.scrollTop - expected) > 1) {
					clearRetainedAnchor();
					return;
				}
			}

			const page = retainedPage(view);
			if (!page) {
				clearRetainedAnchor();
				return;
			}
			if (pageWindow && retainedAnchor.kind === 'outline') {
				alignOutlinePage(page);
				return;
			}
			// Compensate for changes in the height of the inserted content, not for user scrolling.
			const scroll = viewport.scrollTop;
			if (retainedAnchor.top - scroll > viewport.clientHeight) {
				clearRetainedAnchor();
				return;
			}
			const top = contentTop(page);
			viewport.scrollTop = scroll + top - retainedAnchor.top;
			// Carry fractional residuals into the next adjustment if the browser rounds scrollTop.
			retainedAnchor.top += viewport.scrollTop - scroll;
		}

		function scheduleAnchorRestore(view: EditorView): void {
			if (!retainedAnchor || anchorFrame) {
				return;
			}
			anchorFrame = requestAnimationFrame(() => {
				anchorFrame = 0;
				restoreRetainedAnchor(view);
				if (anchorComplete) {
					clearRetainedAnchor();
				}
			});
		}

		function admitNeighbor(): void {
			const pending = waiting;
			if (!pending || !alive || historyNavigationLocked) {
				return;
			}
			if (!canAdmit(pending)) {
				waiting = undefined;
				finishRead(pending, false);
				return;
			}
			const entry = Editors.get(id);
			if (!entry || composing || entry.view.composing) {
				return;
			}
			const { view } = entry;
			waiting = undefined;
			const { target, body, direction } = pending;
			const jumpsHere = outlineDestination?.target.id === target.id;
			if (direction === 'before' && !jumpsHere) {
				const page = view.nodeDOM(0);
				if (page instanceof HTMLElement) {
					startRetainedAnchor(page, firstId(), 'prepend');
				}
			}
			const transaction =
				direction === 'before'
					? prependPagedChapter(view.state.tr, target.id, body)
					: appendPagedChapter(view.state.tr, target.id, body);
			view.dispatch(transaction.setMeta(admissionKey, pending));
			const projected = verified.get(target.id);
			if (!projected) {
				clearRetainedAnchor();
				finishRead(pending, false);
				return;
			}
			admitted.set(target.id, target);
			if (direction === 'before') {
				knownOrder.unshift(target.id);
			} else {
				knownOrder.push(target.id);
			}
			target.onLoaded(projected);
			if (jumpsHere) {
				outlineDestination = undefined;
				// The jump can reveal the end of a short chapter. Wait for another scroll intent there.
				pauseAtForwardEdge = true;
				jumpToLoadedChapter(target.id);
			} else if (direction === 'before') {
				restoreRetainedAnchor(view);
			}
			finishRead(pending, true);
			checkNeighbor();
		}

		async function loadNeighbor(request = neighborAt('after')): Promise<void> {
			if (!request || !canAdmit(request) || neighborStatus === 'loading') {
				return;
			}
			const read = { request };
			activeRead = read;
			neighborDirection = request.direction;
			neighborStatus = 'loading';
			try {
				const body = await request.target.read();
				if (!alive || activeRead !== read || historyNavigationLocked) {
					return;
				}
				if (!body || !canAdmit(request)) {
					finishRead(request, false);
					return;
				}
				waiting = { ...request, body };
				admitNeighbor();
			} catch {
				if (alive && activeRead === read && !historyNavigationLocked) {
					finishRead(request, false);
				}
			} finally {
				if (activeRead === read && !historyNavigationLocked) {
					activeRead = undefined;
				}
			}
		}

		function syncNeighborLock(locked: boolean): void {
			if (neighborsLocked === locked) {
				return;
			}
			neighborsLocked = locked;
			if (locked) {
				clearNavigationAnchor();
				// Unloaded chapters can change even when the parent keeps this editor mounted.
				const interrupted = waiting ?? activeRead?.request;
				if (interrupted) {
					interruptedDirection = interrupted.direction;
					waiting = undefined;
					activeRead = undefined;
					neighborStatus = 'idle';
				}
				return;
			}
			if (failedRequest) {
				const fresh = neighborAt(failedRequest.direction);
				failedRequest = fresh?.target.id === failedRequest.target.id ? fresh : undefined;
				if (!failedRequest) {
					neighborStatus = 'idle';
				}
			}
			const destination = outlineDestination;
			const freshDestination = destination && neighborAt(destination.direction);
			outlineDestination =
				freshDestination?.target.id === destination?.target.id ? freshDestination : undefined;
			const direction = interruptedDirection;
			interruptedDirection = undefined;
			const request = outlineDestination ?? (direction && neighborAt(direction));
			if (request) {
				void loadNeighbor(request);
			}
			checkNeighbor();
		}

		function checkNeighbor(): void {
			if (
				!alive ||
				historyNavigationLocked ||
				neighborStatus !== 'idle' ||
				neighborFrame ||
				!neighborAt('after')
			) {
				return;
			}
			neighborFrame = requestAnimationFrame(() => {
				neighborFrame = 0;
				const end = Editors.get(id)?.view.dom.lastElementChild?.lastElementChild;
				if (!end) {
					return;
				}
				const edge = end.getBoundingClientRect().bottom;
				const bounds = viewport.getBoundingClientRect();
				if (!pauseAtForwardEdge && edge >= bounds.top && edge <= bounds.bottom) {
					void loadNeighbor();
				}
			});
		}

		function resumeForwardLoading(): void {
			if (pauseAtForwardEdge) {
				pauseAtForwardEdge = false;
				checkNeighbor();
			}
		}

		function checkPreviousChapter(projectedTop: number): void {
			if (
				!alive ||
				historyNavigationLocked ||
				projectedTop > BACKWARD_LOAD_EDGE_PX ||
				neighborStatus !== 'idle'
			) {
				return;
			}
			const request = neighborAt('before');
			if (request) {
				void loadNeighbor(request);
			}
		}

		let outlineFrame = 0;
		let chapterRange: { doc: Node; start: number; end: number } | undefined;
		let lastOutlinePosition: OutlinePosition | undefined;

		function measureOutlinePosition(): void {
			const view = Editors.get(id)?.view;
			if (!view || preparingEnd === 'hidden') {
				return;
			}
			const { doc } = view.state;
			const pages = view.dom.children;
			if (pages.length !== doc.childCount || !pages.length) {
				return;
			}
			const top = viewport.getBoundingClientRect().top;
			// Bounded rendering keeps a fixed-size element for every page, even offscreen.
			let low = 0;
			let high = pages.length - 1;
			while (low < high) {
				const middle = Math.floor((low + high) / 2);
				if (pages[middle].getBoundingClientRect().bottom <= top) {
					low = middle + 1;
				} else {
					high = middle;
				}
			}
			if (
				!chapterRange ||
				chapterRange.doc !== doc ||
				low < chapterRange.start ||
				low > chapterRange.end
			) {
				let start = low;
				let end = low;
				while (start > 0 && !doc.child(start).attrs.chapterStart) {
					start--;
				}
				while (end + 1 < doc.childCount && !doc.child(end + 1).attrs.chapterStart) {
					end++;
				}
				chapterRange = { doc, start, end };
			}
			const { start, end } = chapterRange;
			const chapterTop = pages[start].getBoundingClientRect().top;
			const chapterBottom = pages[end].getBoundingClientRect().bottom;
			const chapterId: string = doc.child(start).attrs.chapterStart ?? firstId();
			const fraction = (top - chapterTop) / Math.max(1, chapterBottom - chapterTop);
			const percent = Math.round(100 * Math.min(1, Math.max(0, fraction)));
			if (lastOutlinePosition?.chapterId !== chapterId || lastOutlinePosition.percent !== percent) {
				lastOutlinePosition = { chapterId, percent };
				onOutlinePosition?.(lastOutlinePosition);
			}
		}

		function scheduleOutlinePosition(): void {
			if (!onOutlinePosition || outlineFrame || !alive) {
				return;
			}
			outlineFrame = requestAnimationFrame(() => {
				outlineFrame = 0;
				measureOutlinePosition();
			});
		}

		function onViewportScroll(): void {
			scheduleOutlinePosition();
			if (endRequest) {
				const scrollLimit = viewport.scrollHeight - viewport.clientHeight;
				const expected = Math.min(endRequest.top, scrollLimit);
				if (Math.abs(viewport.scrollTop - expected) > 1) {
					cancelEndJump();
				}
			}
			checkNeighbor();
		}

		function scrollIntent(event: Event): void {
			clearNavigationAnchor();
			if (event instanceof PointerEvent && event.target !== viewport) {
				return;
			}
			if (event instanceof WheelEvent && event.deltaY < 0) {
				const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? viewport.clientHeight : 1;
				checkPreviousChapter(viewport.scrollTop + event.deltaY * unit);
			} else if (!(event instanceof WheelEvent) || event.deltaY > 0) {
				resumeForwardLoading();
			}
		}

		function rangeAcross(view: EditorView): ChapterRange | undefined {
			const { $from: from, $to: to } = view.state.selection;
			const left = pagedChapterAt(from, firstId());
			const right = pagedChapterAt(to, firstId());
			if (left === right) {
				return;
			}
			const ids = [...verified.keys()];
			const start = ids.indexOf(left);
			const end = ids.indexOf(right);
			if (start < 0 || end <= start || (!ownsGitHistory && end !== start + 1)) {
				return;
			}
			const retired = new Set(ids.slice(start + 1, end + 1));
			return { left, right, retired };
		}

		function chapterPair(right: string, bodies: Projection): ChapterPair | undefined {
			const ids = [...bodies.keys()];
			const index = ids.indexOf(right);
			return index > 0 ? { left: ids[index - 1], right } : undefined;
		}

		function pairBodies(bodies: Projection, pair: ChapterPair): PagedChapterWindow {
			return { first: bodies.get(pair.left)!, next: bodies.get(pair.right) };
		}

		function readMerged(range: ChapterRange) {
			const ids = [...verified.keys()].filter((id) => !range.retired.has(id));
			return (doc: Node) => {
				const bodies = readPagedManuscript(doc, ids);
				if (!matchesBodies(verified, bodies, range)) {
					throw new Error('The edit changed an unrelated chapter.');
				}
				return bodies.get(range.left)!;
			};
		}

		function canEditRange(range: ChapterRange): boolean {
			for (const id of range.retired) {
				if (!canEditBoundary(id)) {
					return false;
				}
			}
			return true;
		}

		function canEditBoundary(right: string): boolean {
			return (
				!historyNavigationLocked &&
				(right === chapterId ? alive : !!admitted.get(right)?.canAdmit())
			);
		}

		function mergeBoundary(view: EditorView, event: KeyboardEvent): boolean {
			if (
				verified.size < 2 ||
				composing ||
				view.composing ||
				event.altKey ||
				event.ctrlKey ||
				event.metaKey ||
				event.shiftKey ||
				event.repeat ||
				(event.key !== 'Backspace' && event.key !== 'Delete')
			) {
				return false;
			}
			const direction = event.key === 'Backspace' ? 'backward' : 'forward';
			const { $from: from } = view.state.selection;
			const page =
				direction === 'backward' && from.depth >= 1
					? from.node(1)
					: view.state.doc.maybeChild(from.index(0) + 1);
			const right = page?.attrs.chapterStart;
			if (typeof right !== 'string' || !canEditBoundary(right)) {
				return false;
			}
			const pair = chapterPair(right, verified);
			const merge = pair && mergeAtPagedChapterBoundary(view.state.tr, right, direction);
			if (!merge) {
				return false;
			}
			view.dispatch(closeHistory(merge).setMeta(mergeKey, pair));
			return true;
		}

		function handlePagedKeyDown(view: EditorView, event: KeyboardEvent): boolean {
			if (
				onManuscriptBoundary &&
				(event.key === 'ArrowDown' || event.key === 'ArrowUp') &&
				event.metaKey &&
				!event.shiftKey &&
				!event.altKey &&
				!event.ctrlKey &&
				!event.isComposing &&
				!view.composing &&
				!composing
			) {
				onManuscriptBoundary(event.key === 'ArrowUp' ? 'start' : 'end');
				return true;
			}
			if (event.key !== 'Enter') {
				if (
					!composing &&
					!view.composing &&
					(event.key === 'PageDown' || event.key === 'End' || event.key === 'ArrowDown')
				) {
					clearRetainedAnchor();
					resumeForwardLoading();
				} else if (
					!composing &&
					!view.composing &&
					(event.key === 'PageUp' || event.key === 'Home')
				) {
					clearRetainedAnchor();
					requestAnimationFrame(() => checkPreviousChapter(viewport.scrollTop));
				}
				return mergeBoundary(view, event);
			}
			if (
				!view.editable ||
				composing ||
				view.composing ||
				event.isComposing ||
				event.altKey ||
				event.ctrlKey ||
				event.metaKey ||
				event.shiftKey
			) {
				return false;
			}
			const split = splitPagedContinuation(view.state.tr);
			if (!split) {
				return false;
			}
			continuationSplits.add(split);
			view.dispatch(closeHistory(split));
			return true;
		}

		function copyAcrossPages(view: EditorView, event: ClipboardEvent): boolean {
			const clipboard = event.clipboardData;
			if (!clipboard || view.composing) {
				return false;
			}
			const slice = copyPagedSelection(view.state.selection);
			if (!slice) {
				return refusePlaceholderClipboard(view, event);
			}
			writeClipboard(view, clipboard, slice);
			event.preventDefault();
			return true;
		}

		function writeClipboard(view: EditorView, clipboard: DataTransfer, slice: Slice): void {
			const { dom, text } = view.serializeForClipboard(slice);
			clipboard.clearData();
			clipboard.setData('text/html', dom.innerHTML);
			clipboard.setData('text/plain', text);
		}

		function refusePlaceholderClipboard(view: EditorView, event: ClipboardEvent): boolean {
			if (!pageWindow || !selectionContainsPagePlaceholder(view)) {
				return false;
			}
			event.preventDefault();
			issue =
				'This clipboard action is not supported across unrendered pages in the bounded trial.';
			return true;
		}

		function cutAcrossChapters(view: EditorView, event: ClipboardEvent): boolean {
			const range = rangeAcross(view);
			if (!range) {
				return refusePlaceholderClipboard(view, event);
			}
			event.preventDefault();
			const clipboard = event.clipboardData;
			if (!clipboard || !view.editable || !canEditRange(range) || composing || view.composing) {
				return true;
			}
			const before = pairBodies(verified, range);
			let cut: ReturnType<typeof preparePagedChapterCut>;
			try {
				cut = preparePagedChapterCut(view.state.tr, range.right, before, readMerged(range));
				if (cut) {
					writeClipboard(view, clipboard, cut.slice);
				}
			} catch {
				cut = undefined;
			}
			if (!cut) {
				issue = 'This cut could not be verified. The chapters were not changed.';
				return true;
			}
			rangeEdits.set(cut.transaction, { range, expected: cut.expected });
			view.dispatch(closeHistory(cut.transaction).setMeta('uiEvent', 'cut'));
			return true;
		}

		function replaceAcrossChapters(
			view: EditorView,
			input: string | Slice,
			from: number,
			to: number,
			multiline = false,
		): boolean {
			const { selection } = view.state;
			const range = rangeAcross(view);
			if (!range) {
				return false;
			}
			if (!view.editable || !canEditRange(range) || composing || view.composing) {
				return true;
			}
			const before = pairBodies(verified, range);
			const read = readMerged(range);
			let replacement: ReturnType<typeof preparePagedChapterTextReplacement>;
			if (from === selection.from && to === selection.to) {
				try {
					const transaction = view.state.tr;
					replacement =
						typeof input === 'string'
							? preparePagedChapterTextReplacement(
									transaction,
									range.right,
									before,
									input,
									multiline,
									read,
								)
							: preparePagedChapterPaste(transaction, range.right, before, input, read);
				} catch {
					replacement = undefined;
				}
			}
			if (!replacement) {
				issue = 'This replacement could not be verified. The chapters were not changed.';
				return true;
			}
			rangeEdits.set(replacement.transaction, { range, expected: replacement.expected });
			view.dispatch(closeHistory(replacement.transaction));
			return true;
		}

		function pasteAcrossChapters(view: EditorView, event: ClipboardEvent, slice: Slice): boolean {
			const clipboard = event.clipboardData;
			const text = clipboard?.getData('text/plain') ?? '';
			const { from, to } = view.state.selection;
			const input = clipboard?.types.includes('text/html') ? slice : text;
			return replaceAcrossChapters(view, input, from, to, true);
		}

		function keepClipboardLineBreaks(html: string, view: EditorView): string {
			if (!rangeAcross(view)) {
				return html;
			}
			const template = view.dom.ownerDocument.createElement('template');
			template.innerHTML = html;
			const breaks = template.content.querySelectorAll('br');
			if (!breaks.length) {
				return html;
			}
			for (const lineBreak of breaks) {
				const parent = lineBreak.parentElement;
				if (parent?.tagName === 'P' && parent.childNodes.length === 1) {
					lineBreak.remove();
				} else if (parent?.tagName === 'DIV' && parent.childNodes.length === 1) {
					parent.replaceWith(template.ownerDocument.createElement('p'));
				} else {
					// The paged schema has no inline break node. The paste model splits this text into paragraphs.
					lineBreak.replaceWith('\u2028');
				}
			}
			return template.innerHTML;
		}

		function matchesBodies(
			before: Projection,
			after: Projection,
			changed?: { left: string; right?: string; retired?: ReadonlySet<string> },
		): boolean {
			for (const [id, body] of before) {
				if (id === changed?.left || id === changed?.right || changed?.retired?.has(id)) {
					continue;
				}
				if (!after.get(id)?.eq(body)) {
					return false;
				}
			}
			return true;
		}

		function verifyHistoryRepair(
			transaction: Transaction,
			before: Projection,
			expectedIds: readonly string[],
			pair?: ChapterPair,
		): boolean {
			if (!isHistoryTransaction(transaction)) {
				return false;
			}

			try {
				let steps: readonly AttrStep[] | undefined;
				if (pair) {
					steps = repairPagedChapterRangeHistory(transaction, !before.has(pair.right));
				} else {
					const repair = repairConsumedContinuation(transaction);
					steps = repair ? [repair] : undefined;
					if (!steps) {
						const paragraphRepair = repairPagedParagraphHistory(transaction, before);
						if (paragraphRepair) {
							historyRepairs.set(transaction, paragraphRepair);
							return true;
						}
					}
				}
				if (!steps?.length) {
					return false;
				}
				const repair = new Transform(transaction.doc);
				for (const step of steps) {
					repair.step(step);
				}
				const projection = readPagedManuscript(repair.doc, expectedIds);
				if (
					pair &&
					(!matchesBodies(before, projection, pair) ||
						!verifiesPagedChapterRangeHistory(
							transaction,
							pair.right,
							pairBodies(before, pair),
							pairBodies(projection, pair),
							repair.doc,
						))
				) {
					return false;
				}
				historyRepairs.set(transaction, { steps, projection });
				return true;
			} catch {
				return false;
			}
		}

		function handleBeforeInput(_view: EditorView, event: InputEvent): boolean {
			const { inputType } = event;
			if (inputType === 'historyUndo' || inputType === 'historyRedo') {
				event.preventDefault();
				// Do not navigate in parallel with a native history action we could not cancel.
				if (event.defaultPrevented) {
					onHistoryShortcut?.(inputType === 'historyUndo' ? 'undo' : 'redo');
				}
				return true;
			}
			if (historyNavigationLocked && event.cancelable) {
				event.preventDefault();
				return true;
			}
			return false;
		}

		function isTypingSplit(
			transaction: Transaction,
			previousSelection: Selection,
			before: Projection,
			after: Projection,
		): boolean {
			const oldCursor = previousSelection instanceof TextSelection && previousSelection.$cursor;
			if (!oldCursor) {
				return false;
			}
			const [step] = transaction.steps;
			const simpleSplit =
				transaction.steps.length === 1 &&
				step instanceof ReplaceStep &&
				step.from === oldCursor.pos &&
				step.from === step.to &&
				step.slice.openStart === 1 &&
				step.slice.openEnd === 1;
			if (!simpleSplit && !continuationSplits.has(transaction)) {
				return false;
			}

			const selection = transaction.selection;
			const cursor = selection instanceof TextSelection && selection.$cursor;
			const from = captureEndpoint(oldCursor);
			const to = cursor && captureEndpoint(cursor);
			if (
				!from ||
				!to ||
				to.chapter !== from.chapter ||
				to.block !== from.block + 1 ||
				to.offset !== 0
			) {
				return false;
			}
			const joined = before.get(from.chapter);
			const split = after.get(from.chapter);
			return (
				!!joined &&
				!!split &&
				paragraphSplitOffset(joined, split, from.block) === from.offset &&
				matchesBodies(before, after, { left: from.chapter })
			);
		}

		function changesAuthoredStructure(before: Projection, after: Projection): boolean {
			// A verified merge/range edit removes a chapter; other structural edits change block counts.
			// Admission only adds a chapter, while automatic layout preserves all authored bodies.
			for (const [id, body] of before) {
				if (after.get(id)?.childCount !== body.childCount) {
					return true;
				}
			}
			return false;
		}

		function publishChanges(previous: Projection, authored: Projection): void {
			const openingBefore = previous.get(chapterId);
			const opening = authored.get(chapterId);
			if (opening ? !openingBefore || !opening.eq(openingBefore) : !!openingBefore) {
				const pair = chapterPair(chapterId, opening ? authored : previous);
				onOpeningChange(opening, pair?.left);
			}
			for (const [id, target] of admitted) {
				const before = previous.get(id);
				const body = authored.get(id);
				if (body ? !before || !body.eq(before) : !!before) {
					const pair = chapterPair(id, body ? authored : previous);
					target.onChange(body, pair?.left);
				}
			}
		}

		const verification = new Plugin({
			props: {
				attributes: { role: 'textbox', 'aria-label': 'Paged chapter', 'aria-multiline': 'true' },
				handleKeyDown: handlePagedKeyDown,
				handleTextInput: (view, from, to, text) => replaceAcrossChapters(view, text, from, to),
				handlePaste: pasteAcrossChapters,
				transformPastedHTML: keepClipboardLineBreaks,
				handleDOMEvents: {
					...(ownsGitHistory ? { beforeinput: handleBeforeInput } : {}),
					copy: copyAcrossPages,
					cut: cutAcrossChapters,

					compositionstart() {
						clearNavigationAnchor();
						cancelAnimationFrame(compositionFrame);
						composing = true;
						onComposition(true);
						return false;
					},
					compositionend(view) {
						compositionFrame = requestAnimationFrame(() => settleComposition(view));
						return false;
					},
				},
			},
			appendTransaction(transactions, _before, after) {
				const [root] = transactions;
				if (
					!ownsGitHistory &&
					root &&
					(root.getMeta(mergeKey) || rangeEdits.has(root) || continuationSplits.has(root))
				) {
					return closeHistory(after.tr);
				}
				const repair = root && historyRepairs.get(root);
				if (!repair || after.doc !== root.doc) {
					return;
				}
				// An appended step is part of the history reversal, so Redo also reverses the repair.
				const fix = after.tr;
				for (const step of repair.steps) {
					fix.step(step);
				}
				fix.setStoredMarks(after.storedMarks);
				projections.set(fix.doc, repair.projection);
				if (!layoutStopped) {
					issue = '';
				}
				return fix;
			},
			filterTransaction(transaction, state) {
				const meta = transaction.getMeta(PAGINATION_TRANSACTION_META_KEY);
				const automatic = meta && meta.type !== PageLayoutMetaTransactionType.BreakPeering;
				const admission = transaction.getMeta(admissionKey) as Admission | undefined;
				if (
					historyNavigationLocked &&
					(admission || (!automatic && (transaction.docChanged || transaction.storedMarksSet)))
				) {
					return false;
				}
				if (!transaction.docChanged) {
					return true;
				}
				const deliberateMerge = transaction.getMeta(mergeKey) as ChapterPair | undefined;
				const rangeEdit = rangeEdits.get(transaction);
				const history = isHistoryTransaction(transaction);
				const before = projections.get(state.doc) ?? verified;
				let expectedIds = [...before.keys()];
				let pair = deliberateMerge;
				if (admission) {
					if (admission.direction === 'before') {
						expectedIds.unshift(admission.target.id);
					} else {
						expectedIds.push(admission.target.id);
					}
				} else if (rangeEdit) {
					expectedIds = expectedIds.filter((id) => !rangeEdit.range.retired.has(id));
				} else if (pair) {
					expectedIds = expectedIds.filter((id) => id !== pair?.right);
				} else if (history && admitted.size) {
					const markers = new Set(transaction.doc.children.map((page) => page.attrs.chapterStart));
					const changed = knownOrder.filter((id) => before.has(id) !== markers.has(id));
					if (changed.length === 1) {
						const [right] = changed;
						expectedIds = knownOrder.filter((id) => markers.has(id));
						const index = expectedIds.indexOf(right);
						pair = index > 0 ? { left: expectedIds[index - 1], right } : chapterPair(right, before);
					}
				}
				try {
					if (adjacent && transaction.doc.firstChild?.attrs.chapterStart !== expectedIds[0]) {
						throw new Error('The paged window lost its opening chapter marker.');
					}
					const authored = readPagedManuscript(transaction.doc, expectedIds);
					if (rangeEdit) {
						const { range, expected } = rangeEdit;
						if (
							!authored.get(range.left)?.eq(expected) ||
							!matchesBodies(before, authored, range)
						) {
							throw new Error('Chapter range edit did not match the verified manuscript.');
						}
					} else if (pair) {
						const previous = pairBodies(before, pair);
						const after = pairBodies(authored, pair);
						const matchesPair =
							joinAuthoredChapters(previous).eq(joinAuthoredChapters(after)) ||
							(history &&
								verifiesPagedChapterRangeHistory(transaction, pair.right, previous, after));
						if (!matchesPair || !matchesBodies(before, authored, pair)) {
							throw new Error('Chapter boundary edit changed content outside the verified range.');
						}
					}
					if (automatic || admission) {
						const matchesAdmission =
							!admission ||
							(canAdmit(admission) && authored.get(admission.target.id)?.eq(admission.body));
						if (!matchesAdmission || !matchesBodies(before, authored)) {
							throw new Error('Layout or admission changed the authored manuscript.');
						}
					}
					if (!automatic && !admission) {
						clearNavigationAnchor();
					}
					projections.set(transaction.doc, authored);
					if (onHistoryEdit && !automatic && !admission && !matchesBodies(before, authored)) {
						historyEdits.add(transaction.doc);
					}
					if (
						ownsGitHistory &&
						!automatic &&
						!admission &&
						isTypingSplit(transaction, state.selection, before, authored)
					) {
						typingSplits.add(transaction.doc);
					}
					if (!layoutStopped) {
						issue = '';
					}
					return true;
				} catch {
					if (verifyHistoryRepair(transaction, before, expectedIds, pair)) {
						return true;
					}
					if (automatic) {
						stopLayout();
						issue =
							'Page layout stopped because it could not preserve the chapter. You can save the verified draft.';
					} else {
						issue = 'This edit could not be verified. The chapter was not changed.';
					}
					return false;
				}
			},
			view() {
				return {
					update(view, previousState) {
						if (view.state.doc !== previousState.doc) {
							scheduleAnchorRestore(view);
						}
						const authored = projections.get(view.state.doc);
						if (authored && authored !== verified) {
							const previous = verified;
							verified = authored;
							const boundary =
								ownsGitHistory &&
								!composing &&
								!view.composing &&
								!typingSplits.has(view.state.doc) &&
								changesAuthoredStructure(previous, authored)
									? onHistoryBoundary
									: undefined;
							boundary?.();
							try {
								if (historyEdits.has(view.state.doc)) {
									onHistoryEdit?.({
										before: captureEndpoint(previousState.selection.$head),
										after: captureEndpoint(view.state.selection.$head),
									});
								}
								publishChanges(previous, authored);
								if (historyEdits.has(view.state.doc)) {
									onAuthoredUpdate?.();
								}
							} finally {
								boundary?.();
							}
						}
						if (onCurrentChapter) {
							const head = pagedChapterAt(view.state.selection.$head, firstId());
							if (head !== currentChapter && verified.has(head)) {
								currentChapter = head;
								onCurrentChapter(head);
							}
						}
						if (previousState.doc !== view.state.doc) {
							scheduleOutlinePosition();
						}
						checkNeighbor();
					},
				};
			},
		});

		let dispose: (() => void) | undefined;
		try {
			// History carets need a chapter marker even when neighbor loading is off.
			const initial = paginateChapterFrom(doc, adjacent || ownsGitHistory ? chapterId : null);
			if (!readPagedManuscript(initial, [chapterId]).get(chapterId)?.eq(doc)) {
				throw new Error('Cannot round-trip the opened chapter.');
			}
			dispose = createView(id, title, initial, host, viewport, {
				layout,
				verification,
				pageWindow: pageWindow?.plugin,
				gitHistory: ownsGitHistory,
				inlineCatchUp: ownsGitHistory,
			});
			if (ownsGitHistory) {
				layoutViewId = Editors.get(id)?.viewId;
			}
			navigate = requestOutlineChapter;
			navigateBoundary = jumpToBoundary;
			readLoadedIds = () => [...verified.keys()];
			if (ownsGitHistory) {
				readSelection = captureCurrentSelection;
				restoreSelection = restoreMatchedSelection;
			}
			updateNeighborLock = syncNeighborLock;
		} catch {
			issue = 'Could not open this chapter in the paged editor trial.';
		}
		const unlistenPagination = proseMirrorEventBus.subscribe(({ id: documentId, event }) => {
			if (documentId !== id || event.type !== ProseMirrorEventBusEventType.Paginate) {
				return;
			}
			const view = Editors.get(id)?.view;
			if (endRequest && view && event.paginatedTo >= view.state.doc.childCount) {
				finishEndJump(view);
			}
			const page = view && retainedPage(view);
			const index = page?.dataset.index;
			if (view && index !== undefined && event.paginatedTo > Number(index)) {
				anchorComplete = true;
				scheduleAnchorRestore(view);
			}
		});
		const resize = adjacent
			? new ResizeObserver(() => {
					checkNeighbor();
					scheduleOutlinePosition();
				})
			: undefined;
		resize?.observe(viewport);
		viewport.addEventListener('scroll', onViewportScroll, { passive: true });
		viewport.addEventListener('wheel', scrollIntent, { passive: true });
		viewport.addEventListener('touchmove', scrollIntent, { passive: true });
		viewport.addEventListener('pointerdown', scrollIntent);
		viewport.addEventListener('keydown', clearNavigationAnchor, true);
		retryNeighbor = () => void loadNeighbor(failedRequest);
		checkNeighbor();
		scheduleOutlinePosition();
		return () => {
			alive = false;
			navigate = undefined;
			navigateBoundary = undefined;
			readLoadedIds = undefined;
			readSelection = undefined;
			restoreSelection = undefined;
			updateNeighborLock = undefined;
			cancelEndJump();
			clearRetainedAnchor();
			unlistenPagination();
			cancelAnimationFrame(neighborFrame);
			cancelAnimationFrame(outlineFrame);
			resize?.disconnect();
			viewport.removeEventListener('scroll', onViewportScroll);
			viewport.removeEventListener('wheel', scrollIntent);
			viewport.removeEventListener('touchmove', scrollIntent);
			viewport.removeEventListener('pointerdown', scrollIntent);
			viewport.removeEventListener('keydown', clearNavigationAnchor, true);
			cancelAnimationFrame(compositionFrame);
			if (composing) {
				onComposition(false, true);
			}
			dispose?.();
		};
	});
</script>

{#if !hideTrialLabel}
	<p class="trial-label">
		{gitHistory ? '' : 'Development trial · '}Fixed-size pages · {adjacentChapter
			? 'Load chapters as you scroll'
			: 'One chapter at a time'}
		{#if gitHistory && boundedPages}
			· Bounded page window{/if}
		{#if gitHistory}
			<span role="status"
				>{preparingEnd
					? ' · Preparing the last page…'
					: layoutCatchingUp
						? ' · Catching up with document layout…'
						: ''}</span
			>
		{/if}
	</p>
{:else if preparingEnd || layoutCatchingUp}
	<p class="trial-label" role="status">
		{preparingEnd ? 'Preparing the last page…' : 'Catching up with document layout…'}
	</p>
{/if}
{#if adjacentChapter && (!hideTrialLabel || neighborStatus !== 'idle')}
	<div class="neighbor-feedback" aria-live="polite">
		{#if neighborStatus === 'loading'}
			Loading the {neighborDirection === 'before' ? 'previous' : 'next'} chapter…
		{:else if neighborStatus === 'failed'}
			<button type="button" onclick={() => retryNeighbor?.()}
				>Retry {neighborDirection === 'before' ? 'previous' : 'next'} chapter</button
			>
		{/if}
	</div>
{/if}
{#if issue}<p role="alert">{issue}</p>{/if}
<div
	class="viewport"
	class:gitUndo={gitHistory}
	class:bounded={gitHistory && boundedPages}
	bind:this={viewport}
>
	<div class="host" class:preparingEnd={preparingEnd === 'hidden'} bind:this={host}></div>
</div>

<style>
	.trial-label {
		margin: 0.25rem 0.75rem 0.5rem;
		color: hsl(var(--muted-foreground));
		font-size: 0.875rem;
	}
	.neighbor-feedback {
		min-block-size: 1.5rem;
		padding-inline: 0.75rem;
		font-size: 0.875rem;
	}
	.viewport {
		--paper-gutter: 1.5rem;
		flex: 1;
		min-height: 0;
		min-width: 0;
		overflow: auto;
		background: hsl(var(--muted));
	}
	.host {
		min-inline-size: calc(var(--editor-width) + 2 * var(--paper-gutter));
		padding: var(--paper-gutter);
	}
	.host.preparingEnd {
		opacity: 0;
	}
	.viewport.bounded {
		container-type: size;
	}
	.bounded .host {
		/* A tall viewport needs scroll room below the final fixed-size page. */
		padding-block-end: max(
			var(--paper-gutter),
			calc(100cqh - var(--editor-height) - var(--paper-gutter))
		);
	}
	.host :global(.prosemirror-page) {
		margin-inline: auto;
		background: hsl(var(--background));
		border-color: hsl(var(--border));
		box-shadow: 0 1px 4px hsl(0 0% 0% / 16%);
	}
	.gitUndo .host :global(.prosemirror-page) {
		/* Unfinished pages must not paint over adjacent paper or extend the scroll range. */
		overflow: clip;
	}
	.host :global(.prosemirror-page + .prosemirror-page) {
		margin-block-start: var(--paper-gutter);
	}
	.host :global([contenteditable]) {
		outline: none;
	}
</style>
