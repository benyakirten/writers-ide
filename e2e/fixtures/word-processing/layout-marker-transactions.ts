import { isHistoryTransaction, redoDepth, undoDepth } from 'prosemirror-history';
import { Mark, type Node, type ResolvedPos } from 'prosemirror-model';
import {
	EditorState,
	Plugin,
	TextSelection,
	type Command,
	type Transaction,
} from 'prosemirror-state';
import { AttrStep, canSplit, ReplaceAroundStep, ReplaceStep } from 'prosemirror-transform';
import { encodeMarkedContent, markerSchema } from './layout-marker-model';

const { page, paragraph, heading } = markerSchema.nodes;

type BoundaryPair = {
	boundaryPos: number;
	leftPos: number;
	rightPos: number;
	right: Node;
	rightPage: Node;
};

function directTextblock($pos: ResolvedPos): boolean {
	return (
		$pos.depth === 2 &&
		$pos.node(1).type === page &&
		($pos.parent.type === paragraph || $pos.parent.type === heading)
	);
}

function untouchedFiller(node: Node): boolean {
	return node.eq(paragraph.create({ layoutFiller: true }));
}

function countEndpoints(doc: Node, boundary: string): number {
	let count = 0;
	doc.descendants((node) => {
		if (node.attrs.layoutIn === boundary) {
			count++;
		}
		if (node.attrs.layoutOut === boundary) {
			count++;
		}
		return !node.isTextblock;
	});
	return count;
}

function boundaryPair(doc: Node, rightPageIndex: number): BoundaryPair | null {
	if (!Number.isInteger(rightPageIndex) || rightPageIndex < 1 || rightPageIndex >= doc.childCount) {
		return null;
	}
	const leftPage = doc.child(rightPageIndex - 1);
	const rightPage = doc.child(rightPageIndex);
	const left = leftPage.lastChild;
	const right = rightPage.firstChild;
	if (
		!left ||
		!right ||
		leftPage.type !== page ||
		rightPage.type !== page ||
		left.type !== right.type
	) {
		return null;
	}
	if (!Mark.sameSet(left.marks, right.marks)) {
		return null;
	}
	const boundary = left.attrs.layoutOut;
	if (typeof boundary !== 'string' || !boundary || right.attrs.layoutIn !== boundary) {
		return null;
	}
	if (
		(left.attrs.layoutIn !== null && leftPage.childCount !== 1) ||
		(right.attrs.layoutOut !== null && rightPage.childCount !== 1)
	) {
		return null;
	}
	if (left.type === paragraph) {
		if (
			left.attrs.layoutFiller !== false ||
			right.attrs.layoutFiller !== false ||
			left.attrs.peer !== (left.attrs.layoutIn !== null) ||
			(left.attrs.peer && left.attrs.indent !== 0) ||
			right.attrs.peer !== true ||
			right.attrs.indent !== 0 ||
			left.attrs.align !== right.attrs.align
		) {
			return null;
		}
	} else if (left.type !== heading || left.attrs.level !== right.attrs.level) {
		return null;
	}
	if (countEndpoints(doc, boundary) !== 2) {
		return null;
	}
	const boundaryPos = doc.resolve(0).posAtIndex(rightPageIndex);
	return {
		boundaryPos,
		leftPos: boundaryPos - 1 - left.nodeSize,
		rightPos: boundaryPos + 1,
		right,
		rightPage,
	};
}

// Prepare only a plain-text edit through one verified heading split. Let normal history
// record the text replacement after the page wrappers have been removed from the edit range.
export function prepareJoinedHeadingEdit(
	state: EditorState,
	text: string,
): Transaction | undefined {
	const { selection } = state;
	if (!text || /[\r\n]/.test(text) || !(selection instanceof TextSelection) || selection.empty) {
		return;
	}
	const { $from, $to } = selection;
	if (
		!directTextblock($from) ||
		!directTextblock($to) ||
		$from.parent.type !== heading ||
		$to.parent.type !== heading ||
		$from.parentOffset === 0 ||
		$to.parentOffset === $to.parent.content.size
	) {
		return;
	}
	const leftPage = $from.index(0);
	const rightPage = $to.index(0);
	if (rightPage !== leftPage + 1) {
		return;
	}
	const pair = boundaryPair(state.doc, rightPage);
	if (!pair || pair.leftPos !== $from.before() || pair.rightPos !== $to.before()) {
		return;
	}
	const left = $from.parent;
	const right = $to.parent;
	if (
		(left.attrs.layoutIn && boundaryPair(state.doc, leftPage)?.rightPos !== pair.leftPos) ||
		(right.attrs.layoutOut && boundaryPair(state.doc, rightPage + 1)?.leftPos !== pair.rightPos)
	) {
		return;
	}

	const layout = reuniteMarkedBoundary(state, rightPage);
	const joined = layout.doc.nodeAt(pair.leftPos);
	const mapped = layout.selection;
	const content = left.content.append(right.content);
	const backward = selection.anchor > selection.head;
	if (
		!joined?.content.eq(content) ||
		!(mapped instanceof TextSelection) ||
		mapped.$from.parent !== joined ||
		mapped.$to.parent !== joined ||
		mapped.$from.parentOffset !== $from.parentOffset ||
		mapped.$to.parentOffset !== left.content.size + $to.parentOffset ||
		mapped.anchor > mapped.head !== backward
	) {
		return;
	}
	return layout;
}

function removeUntouchedFillers(tr: Transaction): void {
	const ranges: { from: number; to: number }[] = [];
	tr.doc.forEach((pageNode, pagePos) => {
		if (pageNode.children.every(untouchedFiller)) {
			ranges.push({ from: pagePos, to: pagePos + pageNode.nodeSize });
			return;
		}
		pageNode.forEach((block, offset) => {
			if (untouchedFiller(block)) {
				const from = pagePos + 1 + offset;
				ranges.push({ from, to: from + block.nodeSize });
			}
		});
	});
	for (const { from, to } of ranges.reverse()) {
		tr.delete(from, to);
	}
}

// The fixture history entry targets the document's only authored heading.
// Preflight the whole layout change before handing it to the live editor.
export function prepareSingleHeadingHistory(state: EditorState): Transaction {
	const before = encodeMarkedContent(state.doc);
	const blocks: { type: string }[] = JSON.parse(before);
	if (blocks.length !== 1 || blocks[0].type !== 'heading' || state.doc.childCount > 40) {
		throw new Error(
			'History preparation requires one verified heading within the fixture page limit',
		);
	}
	const layout = state.tr;
	removeUntouchedFillers(layout);
	while (layout.doc.firstChild?.lastChild?.attrs.layoutOut) {
		const staged = EditorState.create({ doc: layout.doc, selection: layout.selection });
		const reunion = reuniteMarkedBoundary(staged, 1);
		for (const step of reunion.steps) {
			layout.step(step);
		}
		removeUntouchedFillers(layout);
		if (layout.doc.childCount >= staged.doc.childCount) {
			throw new Error('History preparation failed to consume a verified page split');
		}
	}
	if (layout.doc.childCount !== 1 || encodeMarkedContent(layout.doc) !== before) {
		throw new Error('History preparation did not preserve the authored heading');
	}
	return automatic(state, layout);
}

function preserveStoredMarks(tr: Transaction, marks: Transaction['storedMarks']): Transaction {
	if (marks !== null) {
		tr.setStoredMarks(marks);
	}
	return tr;
}

function automatic(state: EditorState, tr: Transaction): Transaction {
	tr.setMeta('addToHistory', false);
	return preserveStoredMarks(tr, state.storedMarks);
}

export function splitMarkedBlock(state: EditorState, pos: number, boundary: string): Transaction {
	const $pos = state.doc.resolve(pos);
	const block = $pos.parent;
	if (
		!directTextblock($pos) ||
		$pos.parentOffset === 0 ||
		$pos.parentOffset === block.content.size ||
		block.attrs.layoutFiller === true
	) {
		throw new RangeError(
			'A marked split requires an interior position in a direct paragraph or heading',
		);
	}
	if (!boundary || countEndpoints(state.doc, boundary) !== 0) {
		throw new RangeError('A marked split requires a fresh boundary identifier');
	}
	const rightAttrs = { ...block.attrs, layoutIn: boundary };
	if (block.type === paragraph) {
		Object.assign(rightAttrs, { peer: true, indent: 0 });
	}
	// Check the new token with the fixture schema before using it on either endpoint.
	block.type.create(rightAttrs).check();
	const rightTypes = [
		{ type: page, attrs: $pos.node(1).attrs },
		{ type: block.type, attrs: rightAttrs },
	];
	if (!canSplit(state.doc, pos, 2, rightTypes)) {
		throw new RangeError('Cannot split the marked block at this position');
	}
	const tr = state.tr;
	tr.split(pos, 2, rightTypes);
	const leftPos = tr.mapping.map($pos.before());
	tr.setNodeAttribute(leftPos, 'layoutOut', boundary);
	return automatic(state, tr);
}

export function reuniteMarkedBoundary(state: EditorState, rightPageIndex: number): Transaction {
	const pair = boundaryPair(state.doc, rightPageIndex);
	if (!pair) {
		throw new RangeError('Reunion requires a verified layout boundary pair');
	}
	const tr = state.tr;
	const afterRight = pair.rightPos + pair.right.nodeSize;
	const onlyRightBlock = pair.rightPage.childCount === 1;
	const outgoing = pair.right.attrs.layoutOut;
	if (onlyRightBlock && outgoing === null) {
		tr.insert(afterRight, paragraph.create({ layoutFiller: true }));
	}
	tr.join(tr.mapping.map(pair.boundaryPos), 2);
	const leftPos = tr.mapping.map(pair.leftPos);
	tr.setNodeAttribute(leftPos, 'layoutOut', outgoing);
	if (!onlyRightBlock || outgoing === null) {
		// Map to the start of the remainder, or to the inserted filler on the right.
		const splitPos = tr.mapping.map(afterRight, -1);
		tr.split(splitPos, 1, [{ type: page, attrs: pair.rightPage.attrs }]);
	}
	return automatic(state, tr);
}

export function insertLayoutFiller(state: EditorState, pos: number): Transaction {
	const $pos = state.doc.resolve(pos);
	if ($pos.depth !== 1 || $pos.parent.type !== page) {
		throw new RangeError('A layout filler must be inserted at a direct page block boundary');
	}
	if ($pos.nodeBefore?.attrs.layoutOut != null || $pos.nodeAfter?.attrs.layoutIn != null) {
		throw new RangeError('A layout filler cannot displace a marked boundary endpoint');
	}
	const tr = state.tr;
	tr.insert(pos, paragraph.create({ layoutFiller: true }));
	return automatic(state, tr);
}

function selectionInDirectParagraph(state: EditorState): ResolvedPos | null {
	const selection = state.selection;
	if (!(selection instanceof TextSelection) || !selection.$cursor) {
		return null;
	}
	const $cursor = selection.$cursor;
	return directTextblock($cursor) && $cursor.parent.type === paragraph ? $cursor : null;
}

function isLocalFillerEdit(tr: Transaction, pos: number): boolean {
	for (const [index, step] of tr.steps.entries()) {
		const block = tr.docs[index].nodeAt(pos);
		if (block?.type !== paragraph) {
			return false;
		}
		const end = pos + block.nodeSize;
		if (step instanceof ReplaceStep && step.from > pos && step.to < end) {
			if (
				!step.slice.openStart &&
				!step.slice.openEnd &&
				paragraph.validContent(step.slice.content)
			) {
				continue;
			}
		}
		if (
			step instanceof AttrStep &&
			step.pos === pos &&
			(step.attr === 'align' || step.attr === 'indent')
		) {
			continue;
		}
		// setNodeMarkup replaces only the block wrapper, keeping its entire inline gap.
		if (
			step instanceof ReplaceAroundStep &&
			step.from === pos &&
			step.to === end &&
			step.gapFrom === pos + 1 &&
			step.gapTo === end - 1 &&
			step.insert === 1 &&
			step.slice.openStart === 0 &&
			step.slice.openEnd === 0 &&
			step.slice.content.childCount === 1 &&
			step.slice.content.firstChild?.type === paragraph &&
			step.slice.content.firstChild.content.size === 0
		) {
			continue;
		}
		return false;
	}
	return true;
}

export function promoteEditedFiller(state: EditorState, tr: Transaction): Transaction {
	if (
		tr.before !== state.doc ||
		!tr.docChanged ||
		tr.getMeta('addToHistory') === false ||
		tr.getMeta('paste') ||
		tr.getMeta('uiEvent')
	) {
		return tr;
	}
	const $cursor = selectionInDirectParagraph(state);
	if (!$cursor || !untouchedFiller($cursor.parent)) {
		return tr;
	}
	const pos = $cursor.before();
	if (!isLocalFillerEdit(tr, pos)) {
		return tr;
	}
	const mappedPos = tr.mapping.map(pos, -1);
	const candidate = tr.doc.nodeAt(mappedPos);
	if (
		candidate?.type !== paragraph ||
		candidate.attrs.layoutFiller !== true ||
		candidate.attrs.layoutIn !== null ||
		candidate.attrs.layoutOut !== null ||
		candidate.attrs.peer !== false ||
		!Mark.sameSet(candidate.marks, $cursor.parent.marks) ||
		candidate.eq($cursor.parent)
	) {
		return tr;
	}
	const marks = tr.storedMarks;
	tr.setNodeAttribute(mappedPos, 'layoutFiller', false);
	return preserveStoredMarks(tr, marks);
}

function consumedFillerChain(doc: Node, pageIndex: number, headPos: number) {
	const head = doc.nodeAt(headPos);
	if (head?.type !== paragraph || head.attrs.layoutIn !== null || head.attrs.layoutOut === null) {
		return null;
	}
	const tokens: string[] = [];
	let leftPos = headPos;
	let end = headPos + head.nodeSize - 1;
	for (let index = pageIndex + 1; index < doc.childCount; index++) {
		const pair = boundaryPair(doc, index);
		if (!pair || pair.leftPos !== leftPos || pair.rightPage.childCount !== 1) {
			return null;
		}
		tokens.push(pair.right.attrs.layoutIn);
		end = pair.rightPos + pair.right.nodeSize - 1;
		if (pair.right.attrs.layoutOut === null) {
			return { tokens, end };
		}
		leftPos = pair.rightPos;
	}
	return null;
}

function repairUndoneFiller(undo: Transaction, after: EditorState): Transaction | null {
	const [restore, remove] = undo.steps;
	if (
		undo.steps.length !== 2 ||
		!(restore instanceof AttrStep) ||
		restore.attr !== 'layoutFiller' ||
		restore.value !== true ||
		!(remove instanceof ReplaceStep) ||
		remove.slice.size !== 0
	) {
		return null;
	}

	const before = undo.before;
	const $left = before.resolve(restore.pos);
	if ($left.depth !== 1 || $left.parent.type !== page) {
		return null;
	}
	const chain = consumedFillerChain(before, $left.index(0), restore.pos);
	if (
		!chain ||
		remove.from !== restore.pos + 1 ||
		remove.to !== chain.end ||
		after.doc.childCount !== before.childCount - chain.tokens.length
	) {
		return null;
	}

	const mapped = undo.mapping.mapResult(restore.pos, 1);
	const node = after.doc.nodeAt(mapped.pos);
	const [first, ...rest] = chain.tokens;
	const expected = paragraph.create({ layoutFiller: true, layoutOut: first });
	if (mapped.deleted || !node?.eq(expected) || countEndpoints(after.doc, first) !== 1) {
		return null;
	}
	if (rest.some((token) => countEndpoints(after.doc, token) !== 0)) {
		return null;
	}

	const fix = after.tr.setNodeAttribute(mapped.pos, 'layoutOut', null);
	return preserveStoredMarks(fix, after.storedMarks);
}

export function layoutMarkerUndoRepair(): Plugin {
	return new Plugin({
		appendTransaction(transactions, before, after) {
			if (
				transactions.length !== 1 ||
				!isHistoryTransaction(transactions[0]) ||
				transactions[0].before !== before.doc ||
				transactions[0].doc !== after.doc ||
				undoDepth(after) !== undoDepth(before) - 1 ||
				redoDepth(after) !== redoDepth(before) + 1
			) {
				return null;
			}
			// Append to Undo so history records the inverse repair in the same Redo event.
			return repairUndoneFiller(transactions[0], after);
		},
	});
}

export const enterMarkedBlock: Command = (state, dispatch) => {
	const $cursor = selectionInDirectParagraph(state);
	if (!$cursor || $cursor.parentOffset !== 0) {
		return false;
	}
	if (untouchedFiller($cursor.parent)) {
		if (dispatch) {
			const tr = state.tr;
			tr.setNodeAttribute($cursor.before(), 'layoutFiller', false);
			dispatch(preserveStoredMarks(tr, state.storedMarks));
		}
		return true;
	}
	if ($cursor.parent.attrs.layoutIn === null || $cursor.index(1) !== 0) {
		return false;
	}
	const pair = boundaryPair(state.doc, $cursor.index(0));
	if (!pair || pair.rightPos !== $cursor.before()) {
		return false;
	}
	if (dispatch) {
		const tr = state.tr;
		tr.setNodeAttribute(pair.leftPos, 'layoutOut', null);
		tr.setNodeAttribute(pair.rightPos, 'layoutIn', null);
		tr.setNodeAttribute(pair.rightPos, 'peer', false);
		tr.setNodeAttribute(pair.rightPos, 'indent', paragraph.create().attrs.indent);
		dispatch(preserveStoredMarks(tr, state.storedMarks));
	}
	return true;
};
