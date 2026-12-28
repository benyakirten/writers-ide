import type { EditorView } from 'prosemirror-view';

type Timing = { calls: number; ms: number };

export type PaginatorStepSample = {
	pageAfter: number;
	stepMs: number;
	geometry: Timing;
	firstGeometryMs?: number;
	dispatch: Timing;
};

// A fixture-only probe. Install the wrappers only for a synchronous staged pass
// and never charge geometry read from inside dispatch to both buckets.
export function* observePaginatorSteps(
	view: EditorView,
	pages: Generator<number, number, void>,
	samples: PaginatorStepSample[],
	markFirstRead = false,
): Generator<number, number, void> {
	const elementRect = Element.prototype.getBoundingClientRect;
	const rangeRect = Range.prototype.getBoundingClientRect;
	const computedStyle = window.getComputedStyle;
	const dispatch = view.dispatch;
	let sample: PaginatorStepSample | undefined;
	let inDispatch = false;

	function measureGeometry<T>(read: () => T): T {
		const active = sample;
		if (!active || inDispatch) {
			return read();
		}
		const traceMark =
			markFirstRead && active.geometry.calls === 0
				? `wide-paste-geometry-${samples.length}`
				: undefined;
		if (traceMark) {
			performance.mark(`${traceMark}-begin`);
		}
		const start = performance.now();
		try {
			return read();
		} finally {
			const elapsed = performance.now() - start;
			if (traceMark) {
				performance.mark(`${traceMark}-end`);
			}
			active.firstGeometryMs ??= elapsed;
			active.geometry.calls++;
			active.geometry.ms += elapsed;
		}
	}

	try {
		Element.prototype.getBoundingClientRect = function () {
			return measureGeometry(() => elementRect.call(this));
		};
		Range.prototype.getBoundingClientRect = function () {
			return measureGeometry(() => rangeRect.call(this));
		};
		window.getComputedStyle = function (element, pseudo) {
			return measureGeometry(() => computedStyle.call(window, element, pseudo));
		};
		view.dispatch = (transaction) => {
			const active = sample;
			if (!active || inDispatch) {
				return dispatch.call(view, transaction);
			}
			const start = performance.now();
			inDispatch = true;
			try {
				dispatch.call(view, transaction);
			} finally {
				inDispatch = false;
				active.dispatch.calls++;
				active.dispatch.ms += performance.now() - start;
			}
		};
		while (true) {
			const measured: PaginatorStepSample = {
				pageAfter: 0,
				stepMs: 0,
				geometry: { calls: 0, ms: 0 },
				dispatch: { calls: 0, ms: 0 },
			};
			sample = measured;
			const start = performance.now();
			const step = pages.next();
			measured.stepMs = performance.now() - start;
			sample = undefined;
			if (step.done) {
				return step.value;
			}
			measured.pageAfter = step.value;
			samples.push(measured);
			yield step.value;
		}
	} finally {
		Element.prototype.getBoundingClientRect = elementRect;
		Range.prototype.getBoundingClientRect = rangeRect;
		window.getComputedStyle = computedStyle;
		view.dispatch = dispatch;
		pages.return(0);
	}
}
