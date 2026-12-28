import { Fragment, Schema, Slice, type Node, type ResolvedPos } from 'prosemirror-model';
import { TextSelection, type Selection, type Transaction } from 'prosemirror-state';
import { isHistoryTransaction } from 'prosemirror-history';
import { AttrStep, ReplaceStep, canJoin } from 'prosemirror-transform';
import { PROSEMIRROR_PAGE_CLASS } from '../prosemirror/view/constants';
import { nodes } from '../prosemirror/view/nodes';
import type { PageLayoutProvenance } from '../state/page-layout.svelte';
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

function chapterPage(doc: Node, chapterStart: string | null = null): Node {
	const blocks: Node[] = [];
	doc.forEach((block) => blocks.push(pagedChapterSchema.nodeFromJSON(block.toJSON())));
	return pagedChapterSchema.nodes.page.createChecked({ chapterStart }, blocks);
}

export function appendPagedChapter(transaction: Transaction, id: string, body: Node): Transaction {
	return transaction
		.insert(transaction.doc.content.size, chapterPage(body, id))
		.setMeta('addToHistory', false);
}

export function paginateChapterFrom(doc: Node): Node {
	const page = chapterPage(doc);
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

export function hasPagedChapterStart(doc: Node, id: string): boolean {
	return doc.children.some((page) => page.attrs.chapterStart === id);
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

export function crossesPagedChapter(selection: Selection, id: string): boolean {
	const { $from, $to } = selection;
	for (let index = $from.index(0) + 1; index <= $to.index(0); index++) {
		if ($from.doc.maybeChild(index)?.attrs.chapterStart === id) {
			return true;
		}
	}
	return false;
}

function authoredBlockIndex(endpoint: ResolvedPos): number {
	let blocks = 0;
	for (let index = 0; index <= endpoint.index(0); index++) {
		const page = endpoint.doc.child(index);
		if (page.attrs.chapterStart != null) {
			blocks = 0;
		}
		const limit = index === endpoint.index(0) ? endpoint.index(1) : page.childCount;
		for (let blockIndex = 0; blockIndex < limit; blockIndex++) {
			const block = page.child(blockIndex);
			if (!block.eq(filler) && block.attrs.layoutIn == null) {
				blocks++;
			}
		}
	}
	return blocks;
}

function authoredChapterCut(selection: Selection, id: string, before: PagedChapterWindow) {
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
			block.attrs.layoutIn != null ||
			block.attrs.layoutOut != null ||
			block.attrs.layoutFiller
		) {
			return;
		}
	}
	const leftIndex = authoredBlockIndex($from);
	const rightIndex = authoredBlockIndex($to);
	const left = before.first.child(leftIndex);
	const right = before.next.child(rightIndex);
	const prefix = left.content.cut(0, $from.parentOffset);
	const suffix = right.content.cut($to.parentOffset);
	const joined = left.copy(prefix.append(suffix));
	const preceding = before.first.children.slice(0, leftIndex);
	const following = before.next.children.slice(rightIndex + 1);
	return before.first.copy(Fragment.fromArray([...preceding, joined, ...following]));
}

export function preparePagedChapterCut(
	transaction: Transaction,
	id: string,
	before: PagedChapterWindow,
) {
	const { selection } = transaction;
	const expected = authoredChapterCut(selection, id, before);
	if (!expected) {
		return;
	}
	const slice = copyPagedSelection(selection);
	if (!slice) {
		return;
	}
	const deletion = new ReplaceStep(selection.from, selection.to, Slice.empty);
	const result = transaction.maybeStep(deletion);
	if (!result.doc || !readPagedChapter(result.doc).eq(expected)) {
		return;
	}
	return { transaction: transaction.scrollIntoView(), slice, expected };
}

export function verifiesPagedChapterCutHistory(
	transaction: Transaction,
	id: string,
	before: PagedChapterWindow,
	after: PagedChapterWindow,
): boolean {
	if (after.next) {
		// Undo restores the original selection along with the chapter marker.
		return authoredChapterCut(transaction.selection, id, after)?.eq(before.first) ?? false;
	}
	const steps = transaction.steps.filter(
		(step) => !(step instanceof AttrStep && step.attr === 'index'),
	);
	const [step] = steps;
	if (steps.length !== 1 || !(step instanceof ReplaceStep) || step.slice.size !== 0) {
		return false;
	}
	const from = transaction.before.resolve(step.from);
	const to = transaction.before.resolve(step.to);
	if (!from.parent.inlineContent || !to.parent.inlineContent) {
		return false;
	}
	const selection = new TextSelection(from, to);
	return authoredChapterCut(selection, id, before)?.eq(after.first) ?? false;
}

export function readPagedChapterWindow(doc: Node, expectedNext?: string): PagedChapterWindow {
	const first: Node[] = [];
	let next: Node[] | undefined;
	doc.forEach((page) => {
		const { chapterStart } = page.attrs;
		if (chapterStart != null) {
			if (chapterStart !== expectedNext || next || !first.length) {
				throw new Error('Unexpected chapter boundary.');
			}
			next = [];
		}
		const pages = next ?? first;
		pages.push(page);
	});
	if (expectedNext !== undefined && !next) {
		throw new Error('Missing chapter boundary.');
	}
	return { first: readChapterPages(first), next: next && readChapterPages(next) };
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
