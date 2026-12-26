import type { Node } from 'prosemirror-model';
import { DecorationSet, type Decoration, type EditorView } from 'prosemirror-view';
import { measureParagraphGap } from './manuscript-page-gap';

const lookAhead = 64;
const batchLimit = 2;
const paragraphLimit = 512;

type Batch = { epoch: number; doc: Node; width: number; gaps: Decoration[] };
export type LayoutReport = {
	epoch: number;
	measured: number[];
	batches: number;
	largestBatch: number;
	discarded: number;
	held: boolean;
};

export function nearbyManuscriptLayout(
	view: EditorView,
	viewport: HTMLElement,
	isComposing: () => boolean,
	publish?: (report: LayoutReport) => void,
) {
	let viewportObserver: IntersectionObserver | undefined;
	let frame = 0;
	let epoch = 0;
	let width = 0;
	let doc = view.state.doc;
	let gaps = DecorationSet.empty;
	let candidates = new Map<Element, number>();
	let measured = new Set<number>();
	let batches = 0;
	let largestBatch = 0;
	let discarded = 0;
	let holdNext = false;
	let held: Batch | undefined;

	function report(): void {
		publish?.({
			epoch,
			measured: Array.from(measured),
			batches,
			largestBatch,
			discarded,
			held: !!held,
		});
	}

	function setGaps(next: DecorationSet): void {
		const rect = viewport.getBoundingClientRect();
		const anchor = view.posAtCoords({ left: rect.left + 18, top: rect.top + 8 });
		const position = anchor?.pos;
		const top = position === undefined ? undefined : view.coordsAtPos(position, 1).top;
		gaps = next;
		view.setProps({ decorations: (state) => (state.doc === doc ? gaps : null) });
		if (position !== undefined && top !== undefined) {
			const delta = view.coordsAtPos(position, 1).top - top;
			viewport.scrollTop += delta;
		}
	}

	function paused(): boolean {
		return isComposing() || view.composing;
	}

	function sync(): void {
		if (paused()) {
			return;
		}
		const currentWidth = view.dom.clientWidth;
		const currentDoc = view.state.doc;
		if (currentWidth === width && currentDoc === doc) {
			return;
		}
		epoch++;
		width = currentWidth;
		doc = currentDoc;
		measured = new Set();
		candidates = new Map();
		viewportObserver?.disconnect();
		setGaps(DecorationSet.empty);
		const positions = new Map<Element, number>();
		doc.forEach((node, from) => {
			const element = view.nodeDOM(from);
			if (node.type.name === 'paragraph' && element instanceof HTMLElement) {
				positions.set(element, from);
			}
		});
		const observedEpoch = epoch;
		viewportObserver = new IntersectionObserver(
			(entries) => {
				if (observedEpoch !== epoch) {
					return;
				}
				for (const { target, isIntersecting } of entries) {
					const from = positions.get(target);
					if (from !== undefined && isIntersecting && !measured.has(from)) {
						candidates.set(target, from);
					} else {
						candidates.delete(target);
					}
				}
				schedule();
			},
			{ root: viewport, rootMargin: `${lookAhead}px 0px` },
		);
		for (const element of positions.keys()) {
			viewportObserver.observe(element);
		}
		report();
	}

	function apply(batch: Batch): void {
		if (
			batch.epoch !== epoch ||
			batch.doc !== view.state.doc ||
			batch.width !== view.dom.clientWidth
		) {
			discarded++;
		} else if (batch.gaps.length) {
			setGaps(gaps.add(batch.doc, batch.gaps));
		}
		report();
	}

	function schedule(): void {
		if (!frame && !held && !paused() && candidates.size) {
			frame = requestAnimationFrame(run);
		}
	}

	function run(): void {
		frame = 0;
		if (paused()) {
			return;
		}
		if (view.state.doc !== doc || view.dom.clientWidth !== width) {
			sync();
			return;
		}
		const batch: Batch = { epoch, doc, width, gaps: [] };
		const bounds = viewport.getBoundingClientRect();
		let count = 0;
		for (const [element, from] of candidates) {
			if (count === batchLimit) {
				break;
			}
			candidates.delete(element);
			count++;
			const rect = element.getBoundingClientRect();
			if (rect.bottom < bounds.top - lookAhead || rect.top > bounds.bottom + lookAhead) {
				continue;
			}
			measured.add(from);
			const gap = measureParagraphGap(view, from, paragraphLimit);
			if (gap) {
				batch.gaps.push(gap);
			}
		}
		batches++;
		largestBatch = Math.max(largestBatch, count);
		if (holdNext) {
			holdNext = false;
			held = batch;
			report();
		} else {
			apply(batch);
		}
		schedule();
	}

	const resize = new ResizeObserver(sync);
	resize.observe(view.dom);
	sync();
	return {
		sync,
		resume() {
			sync();
			schedule();
		},
		hold() {
			holdNext = true;
		},
		release() {
			if (held && !paused()) {
				const batch = held;
				held = undefined;
				apply(batch);
				schedule();
			}
		},
		destroy() {
			epoch++;
			resize.disconnect();
			viewportObserver?.disconnect();
			cancelAnimationFrame(frame);
		},
	};
}
