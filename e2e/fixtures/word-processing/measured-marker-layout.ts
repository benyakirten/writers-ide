import type { EditorState, Transaction } from 'prosemirror-state';
import type { EditorView } from 'prosemirror-view';
import { PageLayoutManager } from '$lib/editor/state/pagination/page-layout.svelte';
import { markerSchema } from './layout-marker-model';
import { insertLayoutFiller, splitMarkedBlock } from './layout-marker-transactions';

const layout = new PageLayoutManager();
const { heading, paragraph } = markerSchema.nodes;

function pageOverflows(page: Element): boolean {
	if (!(page instanceof HTMLElement)) {
		throw new Error('Expected an HTML page');
	}
	const bottom = layout.calculatePageBottom(page);
	return Array.from(page.children).some(
		(block) => block.getBoundingClientRect().bottom > bottom + 0.5,
	);
}

export function countOverflowingPages(editor: EditorView): number {
	return Array.from(editor.dom.children).filter(pageOverflows).length;
}

function splitPage(state: EditorState, pos: number): Transaction {
	return state.tr.split(pos).setStoredMarks(state.storedMarks).setMeta('addToHistory', false);
}

// Reuse the real DOM measurements, but build only the fixture's forward transactions.
function nextPage(
	editor: EditorView,
	index: number,
	newBoundary: () => string,
): Transaction | null {
	const page = layout.getPage(editor, index);
	if (!page) {
		throw new Error('Missing experimental page');
	}
	const { state } = editor;
	const bottom = layout.calculatePageBottom(page.pageEl);
	const details = layout.getPageOverflowInformation(editor, bottom, page);
	const start = page.pageOffset + 1;
	if (layout.pageIsOverflowing(details)) {
		const { overflowingNode, overflowingNodeOffset, overflowingEl } = details;
		if (overflowingNode.type !== heading && overflowingNode.type !== paragraph) {
			throw new Error(`No marked split for ${overflowingNode.type.name}`);
		}
		const { splitOffset } = layout.getSplitOffsetForOverflowingElement(
			bottom,
			overflowingNode,
			overflowingEl,
		);
		const pos = start + overflowingNodeOffset + splitOffset;
		if (state.doc.resolve(pos).depth === 2) {
			return splitMarkedBlock(state, pos, newBoundary());
		}
		if (pos > start) {
			return splitPage(state, pos);
		}
		const tr = insertLayoutFiller(state, pos);
		const afterFiller = tr.mapping.map(pos, 1);
		tr.split(afterFiller);
		return tr.setStoredMarks(state.storedMarks);
	}
	if (details.hasDiscoveredPageEnd && details.lastNodeOffset + 1 < page.pageNode.content.size) {
		return splitPage(state, start + details.lastNodeOffset + 1);
	}
	return null;
}

export function paginateMarkedView(
	editor: EditorView,
	newBoundary: () => string,
	through: 'document' | 'first-explicit-break' = 'document',
) {
	let pagesMeasured = 0;
	let layoutTransactions = 0;
	for (let index = 0; index < editor.state.doc.childCount; index++) {
		if (index >= 24) {
			throw new Error('Layout marker fixture exceeded the page limit');
		}
		const transaction = nextPage(editor, index, newBoundary);
		pagesMeasured++;
		if (transaction) {
			editor.dispatch(transaction);
			layoutTransactions++;
		}
		const measuredPage = editor.state.doc.child(index);
		if (
			through === 'first-explicit-break' &&
			measuredPage.lastChild?.type === markerSchema.nodes.pageEnd
		) {
			return { pagesMeasured, layoutTransactions };
		}
	}
	if (through === 'first-explicit-break') {
		throw new Error('The rebuilt prefix did not end at its explicit break');
	}
	return { pagesMeasured, layoutTransactions };
}
