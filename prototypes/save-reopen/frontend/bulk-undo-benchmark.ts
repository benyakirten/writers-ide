import { tick } from 'svelte';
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

export type BulkUndoBenchmarkOptions = {
	profile: IncrementalLoadProfile;
	skipMount: boolean;
};

export interface ObserveUndo {
	(state: BulkUndoSession['current']): void;
}

interface OpenFixture {
	(
		port: Pick<IncrementalPort, 'catalog' | 'body'>,
		observe: ObserveUndo,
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

function checkResult(
	root: HTMLElement,
	session: BulkUndoSession,
	{ profile, skipMount }: BulkUndoBenchmarkOptions,
) {
	const { catalog, view } = session.current;
	const dom = root.querySelector<HTMLElement>('#bulk-undo-chapter-view');
	const editor = dom?.querySelector('.ProseMirror[contenteditable="false"]');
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
	if (skipMount) {
		check(
			stateOnly && !dom.querySelector('.ProseMirror'),
			'State-only mode mounted a view or skipped state creation.',
		);
	} else {
		check(
			!stateOnly && editor?.textContent && !editor.textContent.includes(marker),
			'The editor did not mount the parent chapter.',
		);
	}
	check(view.doc.content.size > 0, 'The restored chapter model is empty.');
	return {
		outlineRows,
		chapterVersion: view.target.bodyVersion,
		chapterModelSize: view.doc.content.size,
	};
}

async function exercise(root: HTMLElement, open: OpenFixture, options: BulkUndoBenchmarkOptions) {
	const { profile, skipMount } = options;
	const reads = auditReads();
	const observer = observeParent();
	const session = await open(reads.port, observer.observe);
	check(session?.current.catalog.point === activePoint, 'Bulk Undo benchmark did not open.');
	const activeEditor = root.querySelector('#bulk-undo-chapter-view .ProseMirror');
	check(
		activeEditor?.textContent?.includes(marker),
		'The starting chapter must mount in both variants.',
	);
	const button = root.querySelector<HTMLButtonElement>('#bulk-undo');
	check(button && !button.disabled, 'Missing Bulk Undo control.');
	await settleFrames();
	const finishIdle = startTimerProbe(performance.now());
	await wait(100);
	const idleTimers = await finishIdle();
	const undo = await measureUndo(button, observer);

	const { catalogPhase, bodyPhase } = reads;
	check(catalogPhase && bodyPhase, 'Missing timed parent reads.');
	check(JSON.stringify(reads.catalogRequests) === '[null,61]', 'Unexpected catalog requests.');
	check(
		JSON.stringify(reads.bodyRequests) === '[[62,"chapter"],[61,"chapter"]]',
		'Unexpected body requests.',
	);
	const restored = checkResult(root, session, options);
	const chapterBytes = new TextEncoder().encode(bodyPhase.body.text).length;
	check(
		profile === 'chapter' ? chapterBytes > 1_000_000 : chapterBytes < 14_000,
		'Wrong chapter size.',
	);
	return {
		profile,
		presentation: skipMount ? 'state-only' : 'mounted',
		...restored,
		chapterBytes,
		undoToOutlineFlushMs: undo.outlineFlushed - undo.start,
		undoToViewFlushMs: undo.viewFlushed - undo.start,
		undoToMountMs: skipMount ? null : undo.viewFlushed - undo.start,
		catalogResponseAtMs: catalogPhase.end - undo.start,
		catalogInvokeMs: catalogPhase.end - catalogPhase.start,
		catalogNativeReadMs: catalogPhase.readMs,
		catalogResponseToOutlineFlushMs: undo.outlineFlushed - catalogPhase.end,
		bodyResponseAtMs: bodyPhase.end - undo.start,
		bodyInvokeMs: bodyPhase.end - bodyPhase.start,
		bodyNativeReadMs: bodyPhase.body.readMs,
		bodyResponseToModelReadyMs: undo.published - bodyPhase.end,
		modelReadyToViewFlushMs: undo.viewFlushed - undo.published,
		modelReadyToMountMs: skipMount ? null : undo.viewFlushed - undo.published,
		firstFrameAfterViewFlushMs: undo.firstFrame - undo.viewFlushed,
		idleTimers,
		undoTimers: undo.timers,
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
