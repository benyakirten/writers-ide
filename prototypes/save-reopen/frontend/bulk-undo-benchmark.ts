import type { EditorView } from 'prosemirror-view';
import { tick } from 'svelte';
import { scrollLayoutBatchSize } from './bulk-undo-scroll-layout';
import type { BulkUndoSession } from './bulk-undo-session';
import {
	incrementalNative,
	type IncrementalBody,
	type IncrementalLoadProfile,
	type IncrementalPort,
} from './incremental-protocol';
import { invoke } from './protocol';

const activePoint = 62;
const parentPoint = 61;
const selected = 'chapter';
const marker = 'Bulk edit at point 62.';
const timerIntervalMs = 8;
const layoutCapBlocks = 40;

export type BulkUndoBenchmarkOptions = {
	profile: IncrementalLoadProfile;
	presentation: 'mounted' | 'detached' | 'state-only' | 'layout-capped' | 'scroll-layout';
};

type ViewConstruction = {
	editor: EditorView;
	hostConnected: boolean;
	constructMs: number;
};

export interface ObserveChapterView {
	(construction: ViewConstruction): void;
}

export interface ObserveUndo {
	(state: BulkUndoSession['current']): void;
}

interface OpenFixture {
	(
		port: Pick<IncrementalPort, 'catalog' | 'body'>,
		observe: ObserveUndo,
		observeView: ObserveChapterView,
	): Promise<BulkUndoSession | undefined>;
}

function check(ok: unknown, message: string): asserts ok {
	if (!ok) {
		throw new Error(message);
	}
}

function wait(ms: number): Promise<void> {
	return new Promise((resolve) => window.setTimeout(resolve, ms));
}

function nextFrame(): Promise<number> {
	return new Promise((resolve) => {
		window.requestAnimationFrame(() => resolve(performance.now()));
	});
}

async function settleFrames(): Promise<number> {
	const firstFrame = await nextFrame();
	await nextFrame();
	return firstFrame;
}

function startFrameProbe(origin: number) {
	const callbacksAtMs: number[] = [];
	let frame = window.requestAnimationFrame(sample);

	function sample(): void {
		callbacksAtMs.push(performance.now() - origin);
		frame = window.requestAnimationFrame(sample);
	}

	return function stopFrames() {
		window.cancelAnimationFrame(frame);
		return callbacksAtMs;
	};
}

function startTimerProbe(origin: number) {
	let stopping = false;
	let samples = 0;
	let worst = { maxOvershootMs: 0, dueMs: 0, firedMs: 0 };
	const done = sampleTimers();

	async function sampleTimers() {
		do {
			const dueMs = performance.now() - origin + timerIntervalMs;
			await wait(timerIntervalMs);
			const firedMs = performance.now() - origin;
			const overshoot = firedMs - dueMs;
			if (samples === 0 || overshoot > worst.maxOvershootMs) {
				worst = { maxOvershootMs: overshoot, dueMs, firedMs };
			}
			samples++;
		} while (!stopping);
		return { samples, ...worst };
	}

	return async function finishProbe() {
		// Keep the last callback so a stall that ends the measured operation is not lost.
		stopping = true;
		return done;
	};
}

function auditReads() {
	const catalogRequests: (number | null)[] = [];
	const bodyRequests: [number, string][] = [];
	let catalogPhase: { start: number; end: number; readMs: number } | undefined;
	let bodyPhase: { start: number; end: number; body: IncrementalBody } | undefined;
	return {
		port: {
			async catalog(point) {
				catalogRequests.push(point ?? null);
				const start = performance.now();
				const catalog = await incrementalNative.catalog(point);
				if (point === parentPoint) {
					catalogPhase = { start, end: performance.now(), readMs: catalog.readMs };
				}
				return catalog;
			},
			async body(point, itemId) {
				bodyRequests.push([point, itemId]);
				const start = performance.now();
				const body = await incrementalNative.body(point, itemId);
				if (point === parentPoint) {
					bodyPhase = { start, end: performance.now(), body };
				}
				return body;
			},
		} satisfies Pick<IncrementalPort, 'catalog' | 'body'>,
		catalogRequests,
		bodyRequests,
		get catalogPhase() {
			return catalogPhase;
		},
		get bodyPhase() {
			return bodyPhase;
		},
	};
}

function observeParent() {
	let outlineFlush: Promise<number> | undefined;
	let resolveFlushed!: (value: { published: number; viewFlushed: number }) => void;
	let rejectFlushed!: (cause: Error) => void;
	const flushed = new Promise<{ published: number; viewFlushed: number }>((resolve, reject) => {
		resolveFlushed = resolve;
		rejectFlushed = reject;
	});

	function observe({ view }: BulkUndoSession['current']): void {
		if (view.target.point !== parentPoint) {
			return;
		}
		if (view.kind === 'loading' && !outlineFlush) {
			outlineFlush = tick().then(() => performance.now());
		} else if (view.kind === 'ready') {
			const published = performance.now();
			void tick().then(() => resolveFlushed({ published, viewFlushed: performance.now() }));
		} else if (view.kind === 'error') {
			rejectFlushed(new Error(view.message));
		}
	}

	return { observe, flushed, outlineFlushed: () => outlineFlush };
}

async function measureUndo(button: HTMLButtonElement, observer: ReturnType<typeof observeParent>) {
	const start = performance.now();
	const finishProbe = startTimerProbe(start);
	const stopFrames = startFrameProbe(start);
	let timeout: number | undefined;
	const deadline = new Promise<never>((_resolve, reject) => {
		timeout = window.setTimeout(() => reject(new Error('Undo chapter did not become ready')), 5000);
	});
	try {
		button.click();
		const ready = await Promise.race([observer.flushed, deadline]);
		const outlineFlushed = await observer.outlineFlushed();
		check(outlineFlushed !== undefined, 'Did not observe the parent outline switch.');
		const firstFrame = await settleFrames();
		const callbacksAtMs = stopFrames();
		return {
			start,
			...ready,
			outlineFlushed,
			firstFrame,
			callbacksAtMs,
			timers: await finishProbe(),
		};
	} finally {
		stopFrames();
		window.clearTimeout(timeout);
		await finishProbe();
	}
}

async function measureReveal(editor: EditorView) {
	const { dom } = editor;
	const parent = dom.parentElement;
	check(
		parent && parent.classList.contains('bulk-undo-layout-capped'),
		'The historical view did not start with a layout cap.',
	);
	const page = dom.querySelector(':scope > .prosemirror-page');
	check(
		page && dom.childElementCount === 1,
		'The layout-cap benchmark requires one bootstrap page.',
	);
	const blocks = page.children.length;
	const first = page.firstElementChild;
	const boundary = page.children[Math.min(blocks, layoutCapBlocks) - 1];
	const firstHidden = page.children[layoutCapBlocks];
	const last = page.lastElementChild;
	check(first && boundary && last, 'Missing top-level chapter blocks.');
	check(
		first.getClientRects().length && boundary.getClientRects().length,
		'The visible prefix has no layout.',
	);
	if (firstHidden) {
		check(
			!firstHidden.getClientRects().length && !last.getClientRects().length,
			'Chapter tail laid out before reveal.',
		);
	}

	await wait(150);
	const doc = editor.state.doc;
	const start = performance.now();
	const finishProbe = startTimerProbe(start);
	try {
		parent.classList.remove('bulk-undo-layout-capped');
		const firstFrame = await nextFrame();
		const secondFrame = await nextFrame();
		const timers = await finishProbe();
		check(
			editor.state.doc === doc && page.children.length === blocks && page.lastElementChild === last,
			'Reveal replaced the chapter or its DOM.',
		);
		check(
			last.getClientRects().length && (!firstHidden || firstHidden.getClientRects().length),
			'The chapter tail did not lay out after reveal.',
		);
		return {
			initialBlocksLaidOut: Math.min(blocks, layoutCapBlocks),
			totalBlocks: blocks,
			firstFrameMs: firstFrame - start,
			secondFrameMs: secondFrame - start,
			timers,
		};
	} finally {
		await finishProbe();
	}
}

function anchorOffset(host: HTMLElement, block: Element): number {
	return block.getBoundingClientRect().top - host.getBoundingClientRect().top + host.scrollTop;
}

async function measureScrollBatch(host: HTMLElement, anchor: Element) {
	const top = host.scrollHeight - host.clientHeight;
	const before = anchorOffset(host, anchor);
	const start = performance.now();
	const finishProbe = startTimerProbe(start);
	try {
		host.scrollTop = top;
		const first = await nextFrame();
		const second = await nextFrame();
		const timers = await finishProbe();
		const offsetChangePx = Math.abs(anchorOffset(host, anchor) - before);
		const scrollChangePx = Math.abs(host.scrollTop - top);
		check(
			offsetChangePx <= 1 && scrollChangePx <= 1,
			'Revealing the tail moved previously visible text.',
		);
		return {
			firstFrameMs: first - start,
			secondFrameMs: second - start,
			maxTimerOvershootMs: timers.maxOvershootMs,
			offsetChangePx,
			scrollChangePx,
		};
	} finally {
		await finishProbe();
	}
}

async function measureScrollLayout(editor: EditorView) {
	const host = editor.dom.parentElement;
	const page = editor.dom.querySelector(':scope > .prosemirror-page');
	check(
		host && host.classList.contains('bulk-undo-scroll-layout') && page,
		'The scroll trial needs a capped, attached pane.',
	);
	const totalBlocks = page.childElementCount;
	const initialBlocks = Math.min(scrollLayoutBatchSize, totalBlocks);
	const last = page.lastElementChild;
	const initialBoundary = page.children[initialBlocks - 1];
	check(
		last && initialBoundary?.getClientRects().length,
		'The initial chapter prefix has no layout.',
	);
	const initialHidden = page.children[initialBlocks];
	if (initialHidden) {
		check(
			!initialHidden.getClientRects().length,
			'The chapter tail was laid out before scrolling.',
		);
		host.scrollTop = 64;
		await settleFrames();
		check(
			Number(host.dataset.revealedBlocks) === initialBlocks,
			'Scrolling away from the end revealed a batch.',
		);
	}

	const doc = editor.state.doc;
	const batches: Awaited<ReturnType<typeof measureScrollBatch>>[] = [];
	for (let revealed = initialBlocks; revealed < totalBlocks; revealed += scrollLayoutBatchSize) {
		const anchor = page.children[revealed - 1];
		const next = Math.min(revealed + scrollLayoutBatchSize, totalBlocks);
		const timing = await measureScrollBatch(host, anchor);
		check(
			Number(host.dataset.revealedBlocks) === next,
			'Scroll did not reveal exactly one bounded batch.',
		);
		check(
			page.children[next - 1]?.getClientRects().length,
			'The newly revealed boundary has no layout.',
		);
		check(
			!page.children[next]?.getClientRects().length,
			'A block beyond the revealed batch was laid out.',
		);
		batches.push(timing);
	}
	check(
		editor.state.doc === doc &&
			page.childElementCount === totalBlocks &&
			page.lastElementChild === last &&
			last.getClientRects().length,
		'Bounded reveal did not preserve the model and DOM through the end of the chapter.',
	);
	return {
		initialBlocks,
		totalBlocks,
		batches: batches.length,
		blocksPerBatch: scrollLayoutBatchSize,
		firstBatch: batches[0] ?? null,
		lastBatch: batches.at(-1) ?? null,
		worstFirstFrameMs: Math.max(0, ...batches.map((batch) => batch.firstFrameMs)),
		worstTimerOvershootMs: Math.max(0, ...batches.map((batch) => batch.maxTimerOvershootMs)),
		maxAnchorShiftPx: Math.max(0, ...batches.map((batch) => batch.offsetChangePx)),
		maxScrollShiftPx: Math.max(0, ...batches.map((batch) => batch.scrollChangePx)),
	};
}

function checkResult(
	root: HTMLElement,
	session: BulkUndoSession,
	{ profile, presentation }: BulkUndoBenchmarkOptions,
	construction: ViewConstruction | undefined,
) {
	const { catalog, view } = session.current;
	const dom = root.querySelector<HTMLElement>('#bulk-undo-chapter-view');
	const inPane = dom?.querySelector('.ProseMirror');
	const outlineRows = root.querySelectorAll('#outline li').length;
	const expectedRows = profile === 'outline' ? 2077 : 77;
	check(catalog.point === parentPoint && catalog.savedPoint === activePoint, 'Wrong Undo point.');
	check(
		outlineRows === expectedRows && catalog.items.length === expectedRows,
		'Wrong outline size.',
	);
	check(view.kind === 'ready' && view.target.itemId === selected, 'Wrong chapter after Undo.');
	check(
		dom?.dataset.point === String(parentPoint) &&
			dom.dataset.bodyVersion === String(view.target.bodyVersion) &&
			dom.dataset.state === 'ready',
		'The chapter pane did not select the parent version.',
	);
	const stateOnly = dom.querySelector('[data-chapter-presentation="state-only"]');
	let editorElements: number | null = null;
	if (presentation === 'state-only') {
		check(
			stateOnly && !inPane && !construction,
			'State-only mode created a view or skipped state creation.',
		);
	} else {
		check(construction && !stateOnly, 'The historical EditorView was not constructed.');
		const { editor, hostConnected } = construction;
		const connected = presentation !== 'detached';
		check(
			hostConnected === connected &&
				editor.dom.isConnected === connected &&
				inPane === (connected ? editor.dom : null),
			'The EditorView was constructed in the wrong DOM tree.',
		);
		const text = editor.dom.textContent;
		check(
			editor.state.doc === view.doc && text && !text.includes(marker),
			'The EditorView did not render the parent chapter.',
		);
		editorElements = editor.dom.querySelectorAll('*').length;
		check(editorElements > 0, 'The historical EditorView did not construct chapter DOM.');
	}
	check(view.doc.content.size > 0, 'The restored chapter model is empty.');
	return {
		outlineRows,
		chapterVersion: view.target.bodyVersion,
		chapterModelSize: view.doc.content.size,
		editorElements,
	};
}

async function exercise(root: HTMLElement, open: OpenFixture, options: BulkUndoBenchmarkOptions) {
	const { profile, presentation } = options;
	const mounted = presentation !== 'detached' && presentation !== 'state-only';
	const reads = auditReads();
	const observer = observeParent();
	let construction: ViewConstruction | undefined;
	const session = await open(reads.port, observer.observe, (event) => {
		construction = event;
	});
	check(session?.current.catalog.point === activePoint, 'Bulk Undo benchmark did not open.');
	const activeEditor = root.querySelector('#bulk-undo-chapter-view .ProseMirror');
	check(
		activeEditor?.textContent?.includes(marker),
		'The starting chapter must mount in every variant.',
	);
	const button = root.querySelector<HTMLButtonElement>('#bulk-undo');
	check(button && !button.disabled, 'Missing Bulk Undo control.');
	await settleFrames();
	const finishIdle = startTimerProbe(performance.now());
	await wait(100);
	const idleTimers = await finishIdle();
	const undo = await measureUndo(button, observer);

	const restored = checkResult(root, session, options, construction);
	let reveal = null;
	if (presentation === 'layout-capped') {
		check(construction, 'Cannot reveal a missing EditorView.');
		reveal = await measureReveal(construction.editor);
	}
	let scrollReveal = null;
	if (presentation === 'scroll-layout') {
		check(construction, 'Cannot scroll a missing EditorView.');
		scrollReveal = await measureScrollLayout(construction.editor);
	}
	const { catalogPhase, bodyPhase } = reads;
	check(catalogPhase && bodyPhase, 'Missing timed parent reads.');
	check(JSON.stringify(reads.catalogRequests) === '[null,61]', 'Unexpected catalog requests.');
	check(
		JSON.stringify(reads.bodyRequests) === '[[62,"chapter"],[61,"chapter"]]',
		'Unexpected body requests.',
	);
	const chapterBytes = new TextEncoder().encode(bodyPhase.body.text).length;
	check(
		profile === 'chapter' ? chapterBytes > 1_000_000 : chapterBytes < 14_000,
		'Wrong chapter size.',
	);
	return {
		profile,
		presentation,
		...restored,
		chapterBytes,
		undoToOutlineFlushMs: undo.outlineFlushed - undo.start,
		undoToViewFlushMs: undo.viewFlushed - undo.start,
		undoToMountMs: mounted ? undo.viewFlushed - undo.start : null,
		editorViewConstructMs: construction?.constructMs ?? null,
		catalogResponseAtMs: catalogPhase.end - undo.start,
		catalogInvokeMs: catalogPhase.end - catalogPhase.start,
		catalogNativeReadMs: catalogPhase.readMs,
		catalogResponseToOutlineFlushMs: undo.outlineFlushed - catalogPhase.end,
		bodyResponseAtMs: bodyPhase.end - undo.start,
		bodyInvokeMs: bodyPhase.end - bodyPhase.start,
		bodyNativeReadMs: bodyPhase.body.readMs,
		bodyResponseToModelReadyMs: undo.published - bodyPhase.end,
		modelReadyToViewFlushMs: undo.viewFlushed - undo.published,
		modelReadyToMountMs: mounted ? undo.viewFlushed - undo.published : null,
		firstFrameAfterViewFlushMs: undo.firstFrame - undo.viewFlushed,
		idleTimers,
		undoTimers: undo.timers,
		reveal,
		scrollReveal,
		frameCallbacksAtMs: undo.callbacksAtMs,
		webViewTimingSupport: {
			longTask: PerformanceObserver.supportedEntryTypes.includes('longtask'),
			longAnimationFrame: PerformanceObserver.supportedEntryTypes.includes('long-animation-frame'),
		},
		catalogRequests: reads.catalogRequests,
		bodyRequests: reads.bodyRequests,
	};
}

export async function runBulkUndoBenchmark(
	root: HTMLElement,
	open: OpenFixture,
	options: BulkUndoBenchmarkOptions,
): Promise<void> {
	let error: string | null = null;
	let measurements: string | null = null;
	try {
		const report = await exercise(root, open, options);
		measurements = JSON.stringify(report);
	} catch (cause) {
		error = String(cause);
	}
	await invoke('finish_smoke', { error, measurements });
}
