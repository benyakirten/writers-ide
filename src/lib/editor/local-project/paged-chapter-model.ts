import { Fragment, Schema, Slice, type Mark, type Node, type ResolvedPos } from 'prosemirror-model';
import { TextSelection, type Selection, type Transaction } from 'prosemirror-state';
import { isHistoryTransaction } from 'prosemirror-history';
import { AttrStep, ReplaceStep, canJoin } from 'prosemirror-transform';
import { PROSEMIRROR_PAGE_CLASS } from '../prosemirror/view/constants';
import { nodes } from '../prosemirror/view/nodes';
import type { PageLayoutProvenance } from '../state/pagination/page-layout.svelte';
import { authoredSchema } from './document';

const continuation = { layoutIn: { default: null }, layoutOut: { default: null } };

export const pagedChapterSchema = new Schema({
	nodes: {
		doc: nodes.doc,
		page: {
			...nodes.page,
			attrs: { ...nodes.page.attrs, chapterStart: { default: null, validate: 'string|null' } },
			toDOM(node) {
				return [
					'div',
					{
						class: PROSEMIRROR_PAGE_CLASS,
						'data-index': node.attrs.index,
						'data-chapter-start': node.attrs.chapterStart,
					},
					0,
				];
			},
		},
		paragraph: {
			...nodes.paragraph,
			parseDOM: authoredSchema.nodes.paragraph.spec.parseDOM,
			attrs: { ...nodes.paragraph.attrs, ...continuation, layoutFiller: { default: false } },
		},
		heading: { ...nodes.heading, attrs: { ...nodes.heading.attrs, ...continuation } },
		text: nodes.text,
		pageEnd: nodes.pageEnd,
	},
	marks: authoredSchema.spec.marks,
});

function chapterPage(doc: Node, chapterStart: string | null, index: number | null = null): Node {
	const blocks: Node[] = [];
	doc.forEach((block) => blocks.push(pagedChapterSchema.nodeFromJSON(block.toJSON())));
	return pagedChapterSchema.nodes.page.createChecked({ chapterStart, index }, blocks);
}

export function appendPagedChapter(transaction: Transaction, id: string, body: Node): Transaction {
	return transaction
		.insert(transaction.doc.content.size, chapterPage(body, id))
		.setMeta('addToHistory', false);
}

export function prependPagedChapter(transaction: Transaction, id: string, body: Node): Transaction {
	return transaction.insert(0, chapterPage(body, id)).setMeta('addToHistory', false);
}

export function paginateChapterFrom(doc: Node, chapterStart: string | null = null): Node {
	// A restored view can mount while transaction guards are still active.
	const page = chapterPage(doc, chapterStart, 0);
	return pagedChapterSchema.topNodeType.createChecked(null, page);
}

const filler = pagedChapterSchema.nodes.paragraph.create({ layoutFiller: true });
const defaultIndent = pagedChapterSchema.nodes.paragraph.create().attrs.indent;

function canReunite(left: Node, right: Node): boolean {
	return (
		left.isTextblock &&
		left.type === right.type &&
		typeof left.attrs.layoutOut === 'string' &&
		left.attrs.layoutOut === right.attrs.layoutIn &&
		(left.type.name === 'heading'
			? left.attrs.level === right.attrs.level
			: left.attrs.align === right.attrs.align)
	);
}

export function chapterPaginationProvenance(): PageLayoutProvenance {
	let split = 0;
	return {
		startsSection: (page) => page.attrs.chapterStart != null,
		continuationPageAttrs: (page) => ({ ...page.attrs, chapterStart: null }),
		createFiller: () => filler,
		isUntouchedFiller: (block) => block.eq(filler),
		recordSplit(tr, left, right) {
			const head = tr.doc.nodeAt(left);
			const tail = tr.doc.nodeAt(right);
			if (!head?.isTextblock || !tail || head.type !== tail.type) {
				throw new Error('Expected a paginated chapter text block.');
			}
			split++;
			const token = `chapter-page-${split}`;
			tr.setNodeAttribute(left, 'layoutOut', token);
			tr.setNodeAttribute(right, 'layoutIn', token);
			if (tail.type.name === 'paragraph') {
				tr.setNodeAttribute(right, 'peer', true);
				tr.setNodeAttribute(right, 'indent', 0);
			}
		},
		canReunite,
		recordReunion(tr, left, right) {
			tr.setNodeAttribute(left, 'layoutOut', right.attrs.layoutOut);
		},
	};
}

export type PagedChapterWindow = { first: Node; next?: Node };

export function joinAuthoredChapters({ first, next }: PagedChapterWindow): Node {
	return next ? first.copy(first.content.append(next.content)) : first;
}

export function mergeAtPagedChapterBoundary(
	transaction: Transaction,
	id: string,
	direction: 'backward' | 'forward',
): Transaction | undefined {
	const { doc, selection } = transaction;
	if (!(selection instanceof TextSelection) || !selection.$cursor) {
		return;
	}
	const cursor = selection.$cursor;
	if (cursor.depth !== 2) {
		return;
	}
	const pageIndex = cursor.index(0);
	let boundary: number;
	if (direction === 'backward') {
		const chapterStart = cursor.node(1).attrs.chapterStart;
		if (chapterStart !== id || cursor.index(1) !== 0 || cursor.parentOffset !== 0) {
			return;
		}
		boundary = cursor.before(1);
	} else {
		const following = doc.maybeChild(pageIndex + 1);
		const current = cursor.node(1);
		if (
			following?.attrs.chapterStart !== id ||
			cursor.parent !== current.lastChild ||
			cursor.parentOffset !== cursor.parent.content.size
		) {
			return;
		}
		boundary = cursor.after(1);
	}
	if (!canJoin(doc, boundary)) {
		return;
	}
	// The inverse of the join retains the removed page wrapper and its chapter ID.
	return transaction.join(boundary).scrollIntoView();
}

export function splitPagedContinuation(transaction: Transaction): Transaction | undefined {
	const { selection } = transaction;
	if (!(selection instanceof TextSelection) || !selection.$cursor) {
		return;
	}
	const cursor = selection.$cursor;
	const paragraph = pagedChapterSchema.nodes.paragraph;
	const { layoutIn, layoutOut } = cursor.parent.attrs;
	if (
		cursor.depth !== 2 ||
		cursor.parent.type !== paragraph ||
		(layoutIn == null && layoutOut == null)
	) {
		return;
	}
	const position = cursor.before(2);
	// At a continuation start the empty left fragment still joins the preceding page's paragraph.
	transaction.split(cursor.pos, 1, [{ type: paragraph, attrs: { layoutOut } }]);
	if (layoutOut != null) {
		transaction.setNodeAttribute(position, 'layoutOut', null);
	}
	return transaction.scrollIntoView();
}

export function crossesPagedChapter(selection: Selection, id: string): boolean {
	const { $from, $to } = selection;
	for (let index = $from.index(0) + 1; index <= $to.index(0); index++) {
		if ($from.doc.maybeChild(index)?.attrs.chapterStart === id) {
			return true;
		}
	}
	return false;
}

function authoredParagraphPosition(endpoint: ResolvedPos): { index: number; offset: number } {
	const end = endpoint.index(0);
	let first = end;
	while (first > 0 && endpoint.doc.child(first).attrs.chapterStart == null) {
		first--;
	}
	let blocks = 0;
	let precedingTextSize = 0;
	for (let index = first; index <= end; index++) {
		const page = endpoint.doc.child(index);
		const limit = index === end ? endpoint.index(1) : page.childCount;
		for (let blockIndex = 0; blockIndex < limit; blockIndex++) {
			const block = page.child(blockIndex);
			if (block.eq(filler)) {
				continue;
			}
			if (block.attrs.layoutIn == null) {
				blocks++;
				precedingTextSize = block.content.size;
			} else {
				precedingTextSize += block.content.size;
			}
		}
	}
	if (endpoint.parent.attrs.layoutIn != null) {
		return { index: blocks - 1, offset: precedingTextSize + endpoint.parentOffset };
	}
	return { index: blocks, offset: endpoint.parentOffset };
}

function authoredChapterReplacement(
	selection: Selection,
	id: string,
	before: PagedChapterWindow,
	insertion: Slice,
) {
	if (
		!(selection instanceof TextSelection) ||
		!before.next ||
		!crossesPagedChapter(selection, id)
	) {
		return;
	}
	const { $from, $to } = selection;

	for (const endpoint of [$from, $to]) {
		const block = endpoint.parent;
		if (
			endpoint.depth !== 2 ||
			block.type !== pagedChapterSchema.nodes.paragraph ||
			block.attrs.layoutFiller
		) {
			return;
		}
	}
	const start = authoredParagraphPosition($from);
	const end = authoredParagraphPosition($to);
	const left = before.first.child(start.index);
	const right = before.next.child(end.index);
	const prefix = left.content.cut(0, start.offset);
	const suffix = right.content.cut(end.offset);
	const inserted: Node[] = [];
	insertion.content.forEach((node) => inserted.push(authoredSchema.nodeFromJSON(node.toJSON())));
	let replacement: Node[];
	if (insertion.openStart === 1) {
		const first = inserted[0];
		const last = inserted[inserted.length - 1];
		replacement = [
			left.copy(prefix.append(first.content)),
			...inserted.slice(1, -1),
			last.copy(last.content.append(suffix)),
		];
	} else {
		const text = Fragment.fromArray(inserted);
		replacement = [left.copy(prefix.append(text).append(suffix))];
	}
	const preceding = before.first.children.slice(0, start.index);
	const following = before.next.children.slice(end.index + 1);
	return before.first.copy(Fragment.fromArray([...preceding, ...replacement, ...following]));
}

export function preparePagedChapterCut(
	transaction: Transaction,
	id: string,
	before: PagedChapterWindow,
	readMerged = readPagedChapter,
) {
	const { selection } = transaction;
	const cut = preparePagedChapterRangeEdit(transaction, id, before, Slice.empty, readMerged);
	if (!cut) {
		return;
	}
	const slice = copyPagedSelection(selection);
	return slice && { ...cut, slice };
}

export function preparePagedChapterTextReplacement(
	transaction: Transaction,
	id: string,
	before: PagedChapterWindow,
	text: string,
	multiline = false,
	readMerged = readPagedChapter,
) {
	if (!text || (!multiline && /[\r\n\u2028\u2029]/.test(text))) {
		return;
	}
	const { $from, $to } = transaction.selection;
	const marks = transaction.storedMarks ?? $from.marksAcross($to);
	const lines = text.split(/\r\n|[\r\n\u2028\u2029]/);
	const paragraphs = lines.map((line) => paragraphWithText(line, marks));
	const insertion = paragraphInsertion(paragraphs);
	return insertion && preparePagedChapterRangeEdit(transaction, id, before, insertion, readMerged);
}

export function preparePagedChapterPaste(
	transaction: Transaction,
	id: string,
	before: PagedChapterWindow,
	clipboardSlice: Slice,
	readMerged = readPagedChapter,
) {
	const { content } = clipboardSlice;
	const blocks = content.content;
	let paragraphs: Node[];
	if (blocks.every((node) => node.isText)) {
		paragraphs = splitClipboardParagraph(content);
	} else if (blocks.every((node) => node.type === pagedChapterSchema.nodes.paragraph)) {
		paragraphs = blocks.flatMap((node) => splitClipboardParagraph(node.content));
	} else {
		return;
	}
	const insertion = paragraphInsertion(paragraphs);
	return insertion && preparePagedChapterRangeEdit(transaction, id, before, insertion, readMerged);
}

function paragraphWithText(text: string, marks: readonly Mark[] | null): Node {
	const node = text ? pagedChapterSchema.text(text, marks) : undefined;
	return pagedChapterSchema.nodes.paragraph.createChecked(null, node);
}

function splitClipboardParagraph(content: Fragment): Node[] {
	const paragraphs: Node[] = [];
	let nodes: Node[] = [];
	for (const node of content.content) {
		if (!node.isText || !node.text) {
			throw new Error('Only text paragraphs can replace a chapter boundary.');
		}
		const lines = node.text.split(/[\u2028\u2029]/);
		for (const [index, line] of lines.entries()) {
			if (index !== 0) {
				paragraphs.push(pagedChapterSchema.nodes.paragraph.createChecked(null, nodes));
				nodes = [];
			}
			if (line) {
				nodes.push(pagedChapterSchema.text(line, node.marks));
			}
		}
	}
	paragraphs.push(pagedChapterSchema.nodes.paragraph.createChecked(null, nodes));
	return paragraphs;
}

function paragraphInsertion(paragraphs: readonly Node[]): Slice | undefined {
	if (!paragraphs.length) {
		return;
	}
	if (paragraphs.length === 1) {
		const { content } = paragraphs[0];
		return content.size ? new Slice(content, 0, 0) : undefined;
	}
	return new Slice(Fragment.fromArray(paragraphs), 1, 1);
}

function isSingleLineText(content: Fragment): boolean {
	return content.content.every(
		(node) => node.isText && !/[\r\n\u2028\u2029]/.test(node.text ?? ''),
	);
}

function preparePagedChapterRangeEdit(
	transaction: Transaction,
	id: string,
	before: PagedChapterWindow,
	insertion: Slice,
	readMerged: (doc: Node) => Node,
) {
	const { selection } = transaction;
	if (!isRangeInsertion(insertion)) {
		return;
	}
	const expected = authoredChapterReplacement(selection, id, before, insertion);
	if (!expected) {
		return;
	}
	const replacement = new ReplaceStep(selection.from, selection.to, insertion);
	const result = transaction.maybeStep(replacement);
	if (!result.doc) {
		return;
	}
	const end = selection.from + insertion.size;
	const markers = chapterRangeMarkers(
		transaction.doc,
		selection.from,
		end,
		selection.$from,
		selection.$to,
	);
	if (!markers) {
		return;
	}
	for (const marker of markers) {
		transaction.step(marker);
	}
	if (!readMerged(transaction.doc).eq(expected)) {
		return;
	}
	transaction.setSelection(TextSelection.create(transaction.doc, end));
	return { transaction: transaction.scrollIntoView(), expected };
}

function isRangeInsertion(slice: Slice): boolean {
	if (!slice.openStart && !slice.openEnd) {
		return isSingleLineText(slice.content);
	}
	return (
		slice.openStart === 1 &&
		slice.openEnd === 1 &&
		slice.content.childCount > 1 &&
		slice.content.content.every(
			(node) => node.type === pagedChapterSchema.nodes.paragraph && isSingleLineText(node.content),
		)
	);
}

function chapterHistoryReplacement(transaction: Transaction) {
	const replacementIndex = transaction.steps.findIndex((step) => step instanceof ReplaceStep);
	const step = transaction.steps[replacementIndex];
	if (!(step instanceof ReplaceStep)) {
		return;
	}
	const otherSteps = transaction.steps.filter((_, index) => index !== replacementIndex);
	const allowed = otherSteps.every(
		(step) => step instanceof AttrStep && (step.attr === 'index' || step.attr === 'layoutOut'),
	);
	if (!allowed) {
		return;
	}
	return { step, beforeStep: transaction.docs[replacementIndex] };
}

function chapterRangeMarkers(
	doc: Node,
	from: number,
	to: number,
	oldStart: ResolvedPos | undefined,
	oldEnd: ResolvedPos,
): AttrStep[] | undefined {
	const start = doc.resolve(from);
	const end = doc.resolve(to);
	const paragraph = pagedChapterSchema.nodes.paragraph;
	if (
		start.parent.type !== paragraph ||
		end.parent.type !== paragraph ||
		oldEnd.parent.type !== paragraph
	) {
		return;
	}
	const markers: AttrStep[] = [];
	const startMarker = oldStart?.parent.attrs.layoutOut;
	// The surviving prefix keeps its incoming marker, but loses any outgoing split consumed by the edit.
	if (
		startMarker != null &&
		!start.sameParent(end) &&
		start.parent.attrs.layoutOut === startMarker
	) {
		markers.push(new AttrStep(start.before(), 'layoutOut', null));
	}
	const endMarker = oldEnd.parent.attrs.layoutOut;
	if (end.parent.attrs.layoutOut !== endMarker) {
		markers.push(new AttrStep(end.before(), 'layoutOut', endMarker));
	}
	return markers;
}

export function repairPagedParagraphHistory(
	transaction: Transaction,
	before: ReadonlyMap<string, Node>,
): { steps: AttrStep[]; projection: ReadonlyMap<string, Node> } | undefined {
	const change = chapterHistoryReplacement(transaction);
	if (!change) {
		return;
	}
	const { step } = change;
	const from = transaction.before.resolve(step.from);
	const to = transaction.before.resolve(step.to);
	const paragraph = pagedChapterSchema.nodes.paragraph;
	if (from.parent.type !== paragraph || to.parent.type !== paragraph) {
		return;
	}
	const ids = [...before.keys()];
	const firstId = ids[0];
	const chapter = pagedChapterAt(from, firstId);
	if (chapter !== pagedChapterAt(to, firstId)) {
		return;
	}
	const body = before.get(chapter);
	if (!body) {
		return;
	}
	const start = authoredParagraphPosition(from);
	const first = body.child(start.index);
	let expected: Node;
	let steps: AttrStep[] | undefined;
	if (step.slice.size === 0 && step.from < step.to) {
		const end = authoredParagraphPosition(to);
		const second = body.child(end.index);
		if (
			end.index !== start.index + 1 ||
			start.offset !== first.content.size ||
			end.offset !== 0 ||
			first.type !== second.type
		) {
			return;
		}
		const joined = first.copy(first.content.append(second.content));
		expected = replaceAuthoredParagraphs(body, start.index, 2, [joined]);
		steps = chapterRangeMarkers(transaction.doc, step.from, step.from, undefined, to);
	} else if (isParagraphSplitStep(step)) {
		const left = first.copy(first.content.cut(0, start.offset));
		const right = first.copy(first.content.cut(start.offset));
		expected = replaceAuthoredParagraphs(body, start.index, 1, [left, right]);
		steps = chapterRangeMarkers(transaction.doc, step.from, step.from + step.slice.size, from, to);
		const incoming = from.parent.attrs.layoutIn;
		if (steps && typeof incoming === 'string') {
			const predecessor = precedingParagraphFragment(from, incoming);
			const block = predecessor === undefined ? undefined : transaction.doc.nodeAt(predecessor);
			if (
				predecessor !== undefined &&
				block?.type === paragraph &&
				block.attrs.layoutOut !== incoming
			) {
				// An inverse history repair may have targeted this marker before reflow moved the split.
				steps.push(new AttrStep(predecessor, 'layoutOut', incoming));
			}
		}
	} else {
		return;
	}
	if (!steps?.length) {
		return;
	}
	let candidate = transaction.doc;
	for (const step of steps) {
		const result = step.apply(candidate);
		if (!result.doc) {
			return;
		}
		candidate = result.doc;
	}
	const projection = readPagedManuscript(candidate, ids);
	const matches = ids.every((id) =>
		projection.get(id)?.eq(id === chapter ? expected : before.get(id)!),
	);
	if (matches) {
		return { steps, projection };
	}
}

function precedingParagraphFragment(cursor: ResolvedPos, token: string): number | undefined {
	let pageStart = cursor.before(1);
	for (let index = cursor.index(0); index >= 0; index--) {
		const page = cursor.doc.child(index);
		const limit = index === cursor.index(0) ? cursor.index(1) : page.childCount;
		let position = index === cursor.index(0) ? cursor.before() : pageStart + page.nodeSize - 1;
		for (let blockIndex = limit - 1; blockIndex >= 0; blockIndex--) {
			const block = page.child(blockIndex);
			position -= block.nodeSize;
			if (!block.eq(filler)) {
				return block.attrs.layoutOut === token && canReunite(block, cursor.parent)
					? position
					: undefined;
			}
		}
		if (page.attrs.chapterStart != null || !index) {
			return;
		}
		pageStart -= cursor.doc.child(index - 1).nodeSize;
	}
}

function isParagraphSplitStep(step: ReplaceStep): boolean {
	const { slice } = step;
	if (
		step.from !== step.to ||
		slice.openStart !== slice.openEnd ||
		slice.content.childCount !== 2
	) {
		return false;
	}
	const emptyParagraph = (node: Node | null) =>
		node?.type === pagedChapterSchema.nodes.paragraph && !node.content.size;
	if (slice.openStart === 1) {
		return slice.content.content.every(emptyParagraph);
	}
	// Undo can join the page wrappers as well as the paragraphs. Redo then restores both.
	return (
		slice.openStart === 2 &&
		!slice.content.lastChild?.attrs.chapterStart &&
		slice.content.content.every(
			(page) =>
				page.type === pagedChapterSchema.nodes.page &&
				page.childCount === 1 &&
				emptyParagraph(page.firstChild),
		)
	);
}

function replaceAuthoredParagraphs(
	body: Node,
	index: number,
	count: number,
	blocks: readonly Node[],
): Node {
	const prefix = body.children.slice(0, index);
	const suffix = body.children.slice(index + count);
	return body.copy(Fragment.fromArray([...prefix, ...blocks, ...suffix]));
}

export function repairPagedChapterRangeHistory(
	transaction: Transaction,
	restoresChapter: boolean,
): AttrStep[] | undefined {
	const change = chapterHistoryReplacement(transaction);
	if (!change) {
		return;
	}
	const { step } = change;
	const oldStart = restoresChapter ? undefined : transaction.before.resolve(step.from);
	const oldEnd = transaction.before.resolve(step.to);
	// Reflow can assign a different continuation marker to the surviving suffix before Undo or Redo.
	return chapterRangeMarkers(
		transaction.doc,
		step.from,
		step.from + step.slice.size,
		oldStart,
		oldEnd,
	);
}

export function verifiesPagedChapterRangeHistory(
	transaction: Transaction,
	id: string,
	before: PagedChapterWindow,
	after: PagedChapterWindow,
	resultDoc = transaction.doc,
): boolean {
	const change = chapterHistoryReplacement(transaction);
	if (!change) {
		return false;
	}
	// Verify in the forward direction for both Undo and Redo.
	const forward = after.next ? change.step.invert(change.beforeStep) : change.step;
	const mergedDoc = after.next ? transaction.before : resultDoc;
	const insertion = rangeHistoryInsertion(forward, mergedDoc);
	if (!insertion || !isRangeInsertion(insertion)) {
		return false;
	}
	const split = after.next ? after : before;
	const merged = after.next ? before : after;
	const splitDoc = after.next ? resultDoc : transaction.before;
	const from = splitDoc.resolve(forward.from);
	const to = splitDoc.resolve(forward.to);
	if (!from.parent.inlineContent || !to.parent.inlineContent) {
		return false;
	}
	const selection = new TextSelection(from, to);
	return authoredChapterReplacement(selection, id, split, insertion)?.eq(merged.first) ?? false;
}

function rangeHistoryInsertion(forward: ReplaceStep, mergedDoc: Node): Slice | undefined {
	const { slice } = forward;
	if (slice.openStart !== 2 || slice.openEnd !== 2) {
		return slice;
	}
	// Reflow can put inserted paragraphs on multiple pages before Undo maps the range back.
	const from = mergedDoc.resolve(forward.from);
	const to = mergedDoc.resolve(forward.from + slice.size);
	if (!from.parent.inlineContent || !to.parent.inlineContent) {
		return;
	}
	const pages = copyPagedSelection(new TextSelection(from, to));
	return pages && paragraphInsertion(pages.content.content);
}

export function pagedChapterAt(position: ResolvedPos, firstId: string): string {
	for (let index = position.index(0); index >= 0; index--) {
		const marker = position.doc.maybeChild(index)?.attrs.chapterStart;
		if (typeof marker === 'string') {
			return marker;
		}
	}
	return firstId;
}

export function pagedChapterDestination(
	doc: Node,
	firstId: string,
	id: string,
): { page: number; text?: number } | undefined {
	let pagePosition = 0;
	let destination: number | undefined;
	for (const page of doc.children) {
		const marker = page.attrs.chapterStart;
		if (destination !== undefined && marker != null) {
			break;
		}
		if ((pagePosition === 0 && id === firstId) || marker === id) {
			destination = pagePosition;
		}
		if (destination !== undefined) {
			let blockPosition = pagePosition + 1;
			for (const block of page.children) {
				if (block.isTextblock && !block.eq(filler)) {
					return { page: destination, text: blockPosition + 1 };
				}
				blockPosition += block.nodeSize;
			}
		}
		pagePosition += page.nodeSize;
	}
	return destination === undefined ? undefined : { page: destination };
}

export function createPagedManuscriptReader() {
	const cache = new WeakMap<Fragment, { pages: readonly Node[]; body: Node }>();
	function read(pages: readonly Node[]) {
		const key = pages[0].content;
		const cached = cache.get(key);
		if (
			cached?.pages.length === pages.length &&
			pages.every((page, index) => page.content === cached.pages[index].content)
		) {
			return cached.body;
		}
		const body = readChapterPages(pages);
		cache.set(key, { pages, body });
		return body;
	}
	return (doc: Node, ids: readonly string[]) => readPagedManuscript(doc, ids, read);
}

export function readPagedManuscript(
	doc: Node,
	ids: readonly string[],
	read = readChapterPages,
): Map<string, Node> {
	const bodies = new Map<string, Node>();
	let index = 0;
	let pages: Node[] = [];
	for (const page of doc.children) {
		const { chapterStart } = page.attrs;
		if (chapterStart != null && !(index === 0 && !pages.length && chapterStart === ids[0])) {
			if (chapterStart !== ids[index + 1] || !pages.length) {
				throw new Error('Unexpected chapter boundary.');
			}
			bodies.set(ids[index], read(pages));
			index++;
			pages = [];
		}
		pages.push(page);
	}
	if (index !== ids.length - 1 || !pages.length) {
		throw new Error('Missing chapter boundary.');
	}
	bodies.set(ids[index], read(pages));
	return bodies;
}

export function readPagedChapterWindow(doc: Node, expectedNext?: string): PagedChapterWindow {
	const ids = expectedNext === undefined ? [''] : ['', expectedNext];
	const bodies = readPagedManuscript(doc, ids);
	return {
		first: bodies.get('')!,
		next: expectedNext === undefined ? undefined : bodies.get(expectedNext),
	};
}

// History can delete an entire continuation chain while keeping the head's outgoing
// marker. Repair only when the deletion joins that verified head and terminal fragment.
export function repairConsumedContinuation(transaction: Transaction): AttrStep | undefined {
	if (!isHistoryTransaction(transaction)) {
		return;
	}
	const steps = transaction.steps.filter(
		(step) => !(step instanceof AttrStep && step.attr === 'index'),
	);
	const [deletion] = steps;
	if (steps.length !== 1 || !(deletion instanceof ReplaceStep) || deletion.slice.size !== 0) {
		return;
	}
	const before = transaction.before;
	const from = before.resolve(deletion.from);
	const to = before.resolve(deletion.to);
	if (from.depth !== 2 || to.depth !== 2 || from.index(0) >= to.index(0)) {
		return;
	}
	const head = from.parent;
	const tail = to.parent;
	if (
		head.type.name !== 'paragraph' ||
		head.attrs.layoutIn != null ||
		head.attrs.layoutFiller ||
		tail.attrs.layoutOut != null ||
		head !== from.node(1).lastChild ||
		tail !== to.node(1).firstChild
	) {
		return;
	}
	let left = head;
	for (let index = from.index(0) + 1; index <= to.index(0); index++) {
		const page = before.child(index);
		const right = page.firstChild;
		if (
			page.attrs.chapterStart != null ||
			!right ||
			!canReunite(left, right) ||
			(index < to.index(0) && page.childCount !== 1)
		) {
			return;
		}
		left = right;
	}
	const headPos = transaction.mapping.map(from.before(2), -1);
	const surviving = transaction.doc.nodeAt(headPos);
	const prefix = head.content.cut(0, from.parentOffset);
	const suffix = tail.content.cut(to.parentOffset);
	if (!surviving?.eq(head.copy(prefix.append(suffix)))) {
		return;
	}
	return new AttrStep(headPos, 'layoutOut', null);
}

/** Copy text across rendered pages, without copying the page wrappers or their markers. */
export function copyPagedSelection(selection: Selection): Slice | undefined {
	if (!(selection instanceof TextSelection) || selection.empty) {
		return;
	}
	const { $from, $to, from, to } = selection;
	if (
		$from.depth !== 2 ||
		$to.depth !== 2 ||
		!$from.parent.isTextblock ||
		!$to.parent.isTextblock ||
		$from.index(0) === $to.index(0)
	) {
		return;
	}
	const blocks: Node[] = [];
	let previous: Node | undefined;
	let valid = true;
	$from.doc.nodesBetween(from, to, (block, position) => {
		if (block.type.name === 'page') {
			return true;
		}
		if (!valid || block.eq(filler)) {
			return false;
		}
		if (block.isTextblock) {
			const start = position + 1;
			const content = block.content.cut(
				Math.max(0, from - start),
				Math.min(block.content.size, to - start),
			);
			if (previous && canReunite(previous, block)) {
				const index = blocks.length - 1;
				const head = blocks[index];
				blocks[index] = head.copy(head.content.append(content));
			} else if (previous && (previous.attrs.layoutOut != null || block.attrs.layoutIn != null)) {
				valid = false;
			} else {
				const attrs = block.type.name === 'heading' ? { level: block.attrs.level } : null;
				blocks.push(block.type.createChecked(attrs, content));
			}
		} else if (block.type.name === 'pageEnd' && previous?.attrs.layoutOut == null) {
			blocks.push(block);
		} else {
			valid = false;
		}
		previous = block;
		return false;
	});
	if (!valid || !blocks[0]?.isTextblock || !blocks.at(-1)?.isTextblock) {
		return;
	}
	return new Slice(Fragment.fromArray(blocks), 1, 1);
}

export function readPagedChapter(doc: Node): Node {
	return readPagedChapterWindow(doc).first;
}

function readChapterPages(pages: readonly Node[]): Node {
	const blocks: Node[] = [];
	const used = new Set<string>();
	let pending: Node | undefined;
	let last: Node | undefined;

	function append(block: Node): void {
		if (block.eq(filler)) {
			return;
		}
		const { layoutIn, layoutOut, layoutFiller, align, indent, peer } = block.attrs;
		const continuation = layoutIn != null;
		if (
			layoutFiller ||
			(block.type.name === 'paragraph' &&
				(align !== 'start' ||
					(continuation ? indent !== 0 || !peer : indent !== defaultIndent || peer)))
		) {
			throw new Error('Paragraph formatting is not supported by the project format.');
		}
		if (continuation !== !!pending || (pending && (!last || !canReunite(last, block)))) {
			throw new Error('Unmatched page continuation.');
		}
		if (layoutOut != null) {
			if (typeof layoutOut !== 'string' || used.has(layoutOut)) {
				throw new Error('Invalid page continuation.');
			}
			used.add(layoutOut);
		}
		const logical = pending ? pending.copy(pending.content.append(block.content)) : block;
		if (layoutOut != null) {
			pending = logical;
			last = block;
			return;
		}
		const json = logical.toJSON();
		if (logical.type.name === 'paragraph') {
			delete json.attrs;
		} else if (logical.type.name === 'heading') {
			json.attrs = { level: logical.attrs.level };
		}
		blocks.push(authoredSchema.nodeFromJSON(json));
		pending = undefined;
		last = undefined;
	}

	for (const page of pages) {
		page.forEach(append);
	}
	if (pending) {
		throw new Error('Missing page continuation.');
	}
	const authored = authoredSchema.topNodeType.createChecked(null, blocks);
	authored.check();
	return authored;
}
