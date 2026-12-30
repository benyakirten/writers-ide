import { Schema, type Node } from 'prosemirror-model';
import { EditorState } from 'prosemirror-state';
import { Decoration, DecorationSet, EditorView } from 'prosemirror-view';
import { nodes } from '../prosemirror/view/nodes';
import { PageLayoutManager } from '../state/pagination/page-layout.svelte';
import { workQueue, type WorkHandle } from '../state/work-queue.svelte';
import { authoredSchema } from './document';

const source = { source: { default: null } };
const stageSchema = new Schema({
	nodes: {
		doc: nodes.doc,
		page: nodes.page,
		paragraph: {
			...authoredSchema.nodes.paragraph.spec,
			attrs: { ...nodes.paragraph.attrs, ...source },
		},
		heading: { ...nodes.heading, attrs: { ...nodes.heading.attrs, ...source } },
		pageEnd: { ...authoredSchema.nodes.pageEnd.spec, attrs: source },
		chapterBoundary: {
			group: 'block',
			attrs: source,
			toDOM: () => ['div', { 'data-chapter-boundary': '' }],
		},
		text: nodes.text,
	},
	marks: authoredSchema.spec.marks,
});

function makeStageState(doc: Node): EditorState {
	const blocks: Node[] = [];
	doc.forEach((block, _offset, index) => {
		if (index === 0 && block.type.name === 'chapterBoundary') {
			return;
		}
		const json = block.toJSON();
		json.attrs = { ...json.attrs, source: index };
		blocks.push(stageSchema.nodeFromJSON(json));
	});
	const page = stageSchema.nodes.page.createChecked({ index: 0 }, blocks);
	const staged = stageSchema.topNodeType.createChecked(null, page);
	return EditorState.create({ doc: staged });
}

function pageGap(height: number): HTMLElement {
	const gap = document.createElement('span');
	gap.dataset.stackedPageGap = '';
	gap.setAttribute('aria-hidden', 'true');
	gap.style.height = `${height}px`;
	return gap;
}

function verifiedGaps(doc: Node, stage: EditorView, paginator: PageLayoutManager): DecorationSet {
	const gaps: Decoration[] = [];
	let index = 1;
	let position = doc.child(0).nodeSize;
	let offset = 0;
	let previousPageSpace = 0;
	stage.state.doc.forEach((page, pagePos, pageIndex) => {
		if (pageIndex > 0) {
			const at = offset ? position + 1 + offset : position;
			const height = 40 + previousPageSpace;
			gaps.push(Decoration.widget(at, () => pageGap(height), { side: -1 }));
		}
		const pageDOM = stage.nodeDOM(pagePos);
		if (!(pageDOM instanceof HTMLElement)) {
			throw new Error('Missing measured page.');
		}
		previousPageSpace = 0;
		page.forEach((block, blockPos) => {
			if (block.attrs.source === null && block.type.name === 'paragraph' && !block.content.size) {
				return;
			}
			const original = doc.maybeChild(index);
			const end = offset + block.content.size;

			if (!original || block.attrs.source !== index || original.type.name !== block.type.name) {
				throw new Error('Pagination changed the order of manuscript blocks.');
			}
			if (original.isTextblock) {
				const expected = original.content.cut(offset, end);
				const actual = original.type.schema.nodeFromJSON(block.toJSON());
				if (
					end > original.content.size ||
					!expected.eq(actual.content) ||
					(block.type.name === 'heading' && original.attrs.level !== block.attrs.level)
				) {
					throw new Error('Pagination changed manuscript text or formatting.');
				}
			}
			if (end === original.content.size) {
				position += original.nodeSize;
				index++;
				offset = 0;
			} else {
				offset = end;
			}
			const element = stage.nodeDOM(pagePos + 1 + blockPos);
			if (element instanceof HTMLElement && block.type.name === 'pageEnd') {
				previousPageSpace = Math.max(
					0,
					paginator.calculatePageBottom(pageDOM) - element.getBoundingClientRect().bottom,
				);
			}
		});
	});
	if (index !== doc.childCount) {
		throw new Error('Pagination left manuscript content out.');
	}
	return DecorationSet.create(doc, gaps);
}

export function manuscriptPaginationTrial(
	view: EditorView,
	mount: HTMLElement,
	isComposing: () => boolean,
	onStatus: (status: 'pending' | 'ready' | 'failed') => void,
) {
	const key = `manuscript-pagination-trial:${crypto.randomUUID()}`;
	const stopQueue = workQueue.start();
	let job: WorkHandle | undefined;
	let current: Node | undefined;
	let destroyed = false;

	function* paginate(doc: Node, signal: AbortSignal) {
		let stage: EditorView | undefined;
		try {
			stage = new EditorView(mount, { state: makeStageState(doc), editable: () => false });
			const paginator = new PageLayoutManager({
				createFiller: (type) => type.create(),
				isUntouchedFiller: (node) => node.attrs.source === null && !node.content.size,
				recordSplit() {},
				canReunite: (left, right) =>
					left.attrs.source !== null && left.attrs.source === right.attrs.source,
				recordReunion() {},
			});
			const pages = paginator.paginateRange(key, stage, 0, undefined, signal);
			let previousPage = -1;
			let previousCount = stage.state.doc.childCount;
			for (const page of pages) {
				const count = stage.state.doc.childCount;
				if (page === previousPage && count >= previousCount) {
					throw new Error('Pagination stopped making progress.');
				}
				if (page > previousPage && page > 0) {
					const completed = stage.state.doc.maybeChild(page - 1);
					if (completed?.childCount === 1 && completed.firstChild?.attrs.source === null) {
						throw new Error('The page cannot fit any manuscript content.');
					}
				}
				previousPage = page;
				previousCount = count;
				yield;
			}
			if (!signal.aborted && view.state.doc === doc && !isComposing()) {
				const gaps = verifiedGaps(doc, stage, paginator);
				view.setProps({ decorations: (state) => (state.doc === doc ? gaps : null) });
				onStatus('ready');
			}
		} catch {
			if (!signal.aborted && view.state.doc === doc) {
				onStatus('failed');
			}
		} finally {
			stage?.destroy();
		}
	}

	function sync(): void {
		const doc = view.state.doc;
		if (destroyed || isComposing() || current === doc) {
			return;
		}
		current = doc;
		onStatus('pending');
		job = workQueue.enqueue({
			key,
			label: 'Measure loaded manuscript pages',
			priority: 'background',
			create: ({ signal }) => paginate(doc, signal),
		});
	}

	sync();
	return {
		sync,
		pause() {
			current = undefined;
			job?.cancel();
		},
		destroy() {
			destroyed = true;
			job?.cancel();
			stopQueue();
		},
	};
}
