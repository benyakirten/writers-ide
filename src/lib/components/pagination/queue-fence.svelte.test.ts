import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import type { EditorView } from 'prosemirror-view';
import { EditorMutationGate } from '$lib/editor/state/editor-mutation-gate';
import { PageObserver, type ObservedPage } from '$lib/editor/state/pagination/page-observer.svelte';
import PageLayout from '$lib/editor/state/pagination/page-layout.svelte';
import Editors from '$lib/editor/prosemirror/prose-mirror-editor.svelte';
import { workQueue } from '$lib/editor/state/work-queue.svelte';
import { PaginationQueue } from './queue.svelte';

vi.mock('$lib/editor/state/pagination/page-observer.svelte', () => {
	class ObserverMock {
		map = $state<Record<string, ObservedPage>>({});
		target(data: ObservedPage) {
			return Math.min(data.viewedPage + 2, data.view.state.doc.childCount);
		}
	}
	return { PageObserver: new ObserverMock() };
});
vi.mock('$lib/editor/state/pagination/page-layout.svelte', () => ({
	default: { paginateRange: vi.fn() },
}));
vi.mock('$lib/editor/prosemirror/prose-mirror-editor.svelte', () => ({
	default: { getView: vi.fn() },
}));

describe('PaginationQueue discard fence', () => {
	let gate: EditorMutationGate;
	let queue: PaginationQueue;
	let frames: Map<number, FrameRequestCallback>;
	let now: number;
	let releases: (() => void)[];
	let signals: AbortSignal[];
	let closed: ReturnType<typeof vi.fn<(aborted: boolean | undefined) => void>>;

	beforeEach(() => {
		vi.useFakeTimers();
		gate = new EditorMutationGate();
		queue = new PaginationQueue(gate);
		frames = new Map();
		now = 0;
		releases = [];
		signals = [];
		closed = vi.fn();
		PageObserver.map = {};
		let nextFrame = 0;
		vi.spyOn(performance, 'now').mockImplementation(() => now);
		vi.stubGlobal(
			'requestAnimationFrame',
			vi.fn((callback: FrameRequestCallback) => {
				nextFrame++;
				frames.set(nextFrame, callback);
				return nextFrame;
			}),
		);
		vi.stubGlobal(
			'cancelAnimationFrame',
			vi.fn((id: number) => frames.delete(id)),
		);
		vi.mocked(Editors.getView).mockImplementation((id) => {
			const data = PageObserver.map[id];
			return data
				? ({ documentId: data.documentId, name: id, view: data.view } as ReturnType<
						typeof Editors.getView
					>)
				: null;
		});
		vi.mocked(PageLayout.paginateRange).mockImplementation(
			function* (_id, _view, _from, to, signal) {
				signals.push(signal!);
				try {
					now += 8;
					yield to!;
					return to!;
				} finally {
					closed(signal?.aborted);
				}
			},
		);
	});

	afterEach(() => {
		for (const release of releases.reverse()) {
			release();
		}
		for (const handle of workQueue.jobs) {
			handle.cancel();
		}
		PageObserver.map = {};
		flushSync();
		vi.clearAllTimers();
		vi.useRealTimers();
		vi.restoreAllMocks();
		vi.resetAllMocks();
		vi.unstubAllGlobals();
	});

	function addView(viewId = 'a') {
		PageObserver.map[viewId] = {
			viewId,
			documentId: 'doc',
			view: { composing: false, state: { doc: { childCount: 8 } } } as EditorView,
			viewedPage: 0,
			paginatedTo: 0,
			revision: 0,
			observer: {} as ObservedPage['observer'],
		};
		return PageObserver.map[viewId];
	}

	function start() {
		const release = queue.start();
		releases.push(release);
		flushSync();
		return release;
	}

	function frame() {
		const callbacks = [...frames.values()];
		frames.clear();
		for (const callback of callbacks) {
			callback(now);
		}
		flushSync();
	}

	it('keeps normal pagination live before confirmation and immediately removes all owned work', () => {
		const data = addView();
		addView('b');
		start();
		const handles = queue.jobs.map((job) => job.handle);
		frame();
		expect(data.paginatedTo).toBe(1);
		handles[1].pause();
		gate.confirm();
		expect(queue.jobs).toEqual([]);
		expect(queue.catchUp).toBeUndefined();
		expect(workQueue.jobs).toEqual([]);
		for (const handle of handles) {
			expect(handle.status).toBe('cancelled');
		}
		expect(signals[0].aborted).toBe(true);
		expect(closed).toHaveBeenCalledExactlyOnceWith(true);
		gate.confirm();
		expect(closed).toHaveBeenCalledOnce();
	});

	it('does not create jobs when confirmed before start or before the initial effect runs', () => {
		addView();
		gate.confirm();
		const enqueue = vi.spyOn(workQueue, 'enqueue');
		const stop = start();
		expect(enqueue).not.toHaveBeenCalled();
		expect(queue.jobs).toEqual([]);
		stop();
		stop();
		gate = new EditorMutationGate();
		queue = new PaginationQueue(gate);
		releases.push(queue.start());
		gate.confirm();
		flushSync();
		expect(enqueue).not.toHaveBeenCalled();
		expect(frames.size).toBe(0);
	});

	it('retains its shared scheduler lease on confirmation and leaves unrelated work runnable', () => {
		addView();
		const release = start();
		const pagination = queue.jobs[0].handle;
		const ran = vi.fn();
		const unrelated = workQueue.enqueue({
			key: 'plugin:unrelated',
			viewId: 'a',
			documentId: 'doc',
			label: 'Unrelated work',
			create: function* () {
				ran();
				yield;
			},
		});
		gate.confirm();
		expect(pagination.status).toBe('cancelled');
		expect(workQueue.jobs).toEqual([unrelated]);
		frame();
		expect(ran).toHaveBeenCalledOnce();
		expect(unrelated.status).toBe('completed');
		release();
	});

	it('owns one subscription and lease across repeated starts and idempotent stops', () => {
		addView();
		const unsubscribe = vi.fn();
		const subscribe = gate.subscribe.bind(gate);
		const subscription = vi.spyOn(gate, 'subscribe').mockImplementation((callback) => {
			const dispose = subscribe(callback);
			return () => {
				unsubscribe();
				dispose();
			};
		});
		const workStart = vi.spyOn(workQueue, 'start');
		const stopA = start();
		const stopB = start();
		expect(subscription).toHaveBeenCalledOnce();
		expect(workStart).toHaveBeenCalledOnce();
		stopA();
		stopA();
		expect(unsubscribe).not.toHaveBeenCalled();
		stopB();
		stopB();
		expect(unsubscribe).toHaveBeenCalledOnce();
		expect(queue.jobs).toEqual([]);
		expect(vi.getTimerCount()).toBe(0);
		gate.confirm();
		const stopC = start();
		expect(subscription).toHaveBeenCalledTimes(2);
		expect(queue.jobs).toEqual([]);
		stopC();
		expect(unsubscribe).toHaveBeenCalledTimes(2);
	});

	it('does not reschedule from pending reactive updates, timers, scrolling, or later owners', () => {
		const data = addView();
		const stop = start();
		const enqueue = vi.spyOn(workQueue, 'enqueue');
		data.revision++;
		gate.confirm();
		for (let index = 0; index < 5; index++) {
			data.viewedPage = index;
			data.revision++;
			addView(`late-${index}`);
			vi.advanceTimersByTime(200);
			flushSync();
			frame();
		}
		stop();
		start();
		expect(enqueue).not.toHaveBeenCalled();
		expect(PageLayout.paginateRange).not.toHaveBeenCalled();
		expect(queue.jobs).toEqual([]);
		expect(workQueue.jobs).toEqual([]);
		expect(frames.size).toBe(0);
	});

	it('closes a yielded page iterator without replaying its stale next step', () => {
		const data = addView();
		const resumed = vi.fn();
		vi.mocked(PageLayout.paginateRange).mockImplementation(
			function* (_id, _view, from, _to, signal) {
				signals.push(signal!);
				try {
					now += 8;
					yield from;
					resumed();
					return from + 1;
				} finally {
					closed(signal?.aborted);
				}
			},
		);
		start();
		const handle = queue.jobs[0].handle;
		frame();
		gate.confirm();
		frame();
		expect(resumed).not.toHaveBeenCalled();
		expect(signals[0].aborted).toBe(true);
		expect(closed).toHaveBeenCalledExactlyOnceWith(true);
		expect(data.paginatedTo).toBe(0);
		expect(handle.status).toBe('cancelled');
		expect(handle.error).toBeUndefined();
		expect(queue.jobs).toEqual([]);
	});

	it('honors reentrant confirmation inside the current page step without publishing progress', () => {
		const data = addView();
		const resumed = vi.fn();
		vi.mocked(PageLayout.paginateRange).mockImplementation(
			function* (_id, _view, _from, to, signal) {
				try {
					gate.confirm();
					expect(signal?.aborted).toBe(true);
					expect(queue.jobs).toEqual([]);
					yield to!;
					resumed();
					return to!;
				} finally {
					closed(signal?.aborted);
				}
			},
		);
		start();
		const handle = queue.jobs[0].handle;
		frame();
		frame();
		expect(resumed).not.toHaveBeenCalled();
		expect(closed).toHaveBeenCalledExactlyOnceWith(true);
		expect(data.paginatedTo).toBe(0);
		expect(handle.progress).toEqual({});
		expect(handle.status).toBe('cancelled');
		expect(handle.error).toBeUndefined();
		expect(workQueue.jobs).toEqual([]);
		expect(frames.size).toBe(0);
	});

	it('checks the gate again if editor lookup confirms during reactive synchronization', () => {
		addView();
		const lookup = vi.mocked(Editors.getView).getMockImplementation()!;
		vi.mocked(Editors.getView).mockImplementation((id) => {
			gate.confirm();
			return lookup(id);
		});
		const enqueue = vi.spyOn(workQueue, 'enqueue');
		start();
		expect(enqueue).not.toHaveBeenCalled();
		expect(queue.jobs).toEqual([]);
	});
});
