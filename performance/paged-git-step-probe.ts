import type { Page } from '@playwright/test';

type Step = { start: number; end: number; pagePassMs: number; pageDispatchMs: number };

export async function installPaginationStepProbe(page: Page) {
	const paths = {
		queue: '/src/lib/editor/state/work-queue.svelte.ts',
		layout: '/src/lib/editor/state/page-layout.svelte.ts',
	};
	return page.evaluateHandle(async (paths) => {
		const { workQueue }: typeof import('../src/lib/editor/state/work-queue.svelte') = await import(
			paths.queue
		);
		const {
			PageLayoutManager,
		}: typeof import('../src/lib/editor/state/pagination/page-layout.svelte') = await import(
			paths.layout
		);
		const enqueue = workQueue.enqueue;
		const paginate = PageLayoutManager.prototype.paginate;
		let capture: { steps: Step[]; frameTimes: number[] } | undefined;
		let activeStep: Step | undefined;
		let frame = 0;

		PageLayoutManager.prototype.paginate = function (view, pageNumber) {
			const step = activeStep;
			if (!step) {
				return paginate.call(this, view, pageNumber);
			}
			const dispatch = view.dispatch;
			view.dispatch = (transaction) => {
				const start = performance.now();
				try {
					return dispatch.call(view, transaction);
				} finally {
					step.pageDispatchMs += performance.now() - start;
				}
			};
			const start = performance.now();
			try {
				return paginate.call(this, view, pageNumber);
			} finally {
				step.pagePassMs += performance.now() - start;
				view.dispatch = dispatch;
			}
		};

		workQueue.enqueue = function (options) {
			if (!options.key.startsWith('pagination:')) {
				return enqueue.call(this, options);
			}
			return enqueue.call(this, {
				...options,
				create(context) {
					const iterator = options.create(context);
					const next = iterator.next.bind(iterator);
					iterator.next = (...args) => {
						const active = capture;
						if (!active) {
							return next(...args);
						}
						const step = { start: performance.now(), end: 0, pagePassMs: 0, pageDispatchMs: 0 };
						activeStep = step;
						try {
							return next(...args);
						} finally {
							activeStep = undefined;
							step.end = performance.now();
							active.steps.push(step);
						}
					};
					return iterator;
				},
			});
		};

		function sample(): void {
			if (capture) {
				capture.frameTimes.push(performance.now());
				frame = requestAnimationFrame(sample);
			}
		}

		return {
			start() {
				capture = { steps: [], frameTimes: [] };
				frame = requestAnimationFrame(sample);
			},
			stop() {
				const result = capture;
				capture = undefined;
				cancelAnimationFrame(frame);
				workQueue.enqueue = enqueue;
				PageLayoutManager.prototype.paginate = paginate;
				const mark = performance.getEntriesByName('retention:click-delivered', 'mark').at(-1);
				if (!result || !mark) {
					throw new Error('Expected a pagination capture and a delivered click.');
				}
				return { ...result, clickTime: mark.startTime };
			},
		};
	}, paths);
}

export function summarizePaginationSteps(steps: Step[], frameTimes: number[], clickTime: number) {
	const beforeClick = steps.filter((step) => step.end <= clickTime);
	const preClickFrames = frameTimes.filter((time) => time <= clickTime);
	const gaps = preClickFrames.slice(1).map((end, index) => {
		const start = preClickFrames[index];
		const enclosed = beforeClick.filter((step) => step.start >= start && step.end <= end);
		const durations = enclosed.map((step) => step.end - step.start);
		return {
			gapMs: end - start,
			stepCount: durations.length,
			stepTotalMs: durations.reduce((sum, duration) => sum + duration, 0),
			longestStepMs: Math.max(0, ...durations),
			pagePassMs: enclosed.reduce((sum, step) => sum + step.pagePassMs, 0),
			pageDispatchMs: enclosed.reduce((sum, step) => sum + step.pageDispatchMs, 0),
		};
	});
	gaps.sort((first, second) => second.gapMs - first.gapMs);
	return {
		stepCount: beforeClick.length,
		longestStepMs: Math.max(0, ...beforeClick.map((step) => step.end - step.start)),
		slowestGaps: gaps.slice(0, 8),
	};
}
