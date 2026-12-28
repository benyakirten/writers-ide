import { baseKeymap, toggleMark } from 'prosemirror-commands';
import { closeHistory, history, isHistoryTransaction, redo, undo } from 'prosemirror-history';
import { keymap } from 'prosemirror-keymap';
import { Fragment, Schema, Slice, type Node, type ResolvedPos } from 'prosemirror-model';
import {
	EditorState,
	NodeSelection,
	Plugin,
	Selection,
	TextSelection,
	type Command,
	type Transaction,
} from 'prosemirror-state';
import { ReplaceStep } from 'prosemirror-transform';
import { Decoration, DecorationSet } from 'prosemirror-view';
import { authoredSchema, blankChapter } from './document';
import type { Chapter } from './project';

const schema = new Schema({
	// Key title edits by chapter ID so prepending an unread chapter cannot retarget Undo.
	nodes: authoredSchema.spec.nodes
		.update('doc', {
			...authoredSchema.nodes.doc.spec,
			attrs: {
				chapterTitles: { default: Object.freeze({}) },
				explicitChapterHead: { default: false },
			},
		})
		.addToEnd('chapterBoundary', {
			group: 'block',
			selectable: false,
			// Required attributes also prevent clipboard slice context from creating this node.
			attrs: { nextId: { validate: 'string' }, title: { validate: 'string' } },
			toDOM: () => [
				'div',
				{
					'data-chapter-boundary': '',
					role: 'separator',
					'aria-label': 'Chapter boundary',
					title: 'Chapter boundary · Delete to merge chapters',
				},
			],
		}),
	marks: authoredSchema.spec.marks,
});
const boundaryType = schema.nodes.chapterBoundary;

type Direction = -1 | 1;

function adjacentBoundary(position: ResolvedPos, direction: Direction) {
	if (position.depth !== 1 || !position.parent.isTextblock) {
		return null;
	}
	const expectedOffset = direction < 0 ? 0 : position.parent.content.size;
	if (position.parentOffset !== expectedOffset) {
		return null;
	}
	const edge = direction < 0 ? position.before() : position.after();
	const resolved = position.doc.resolve(edge);
	const neighbor = direction < 0 ? resolved.nodeBefore : resolved.nodeAfter;
	if (neighbor?.type !== boundaryType) {
		return null;
	}
	const from = direction < 0 ? edge - neighbor.nodeSize : edge;
	const isHead = from === 0 && position.doc.attrs.explicitChapterHead;
	return { from, to: from + neighbor.nodeSize, isHead };
}

function removeAdjacentBoundary(direction: Direction): Command {
	return (state, dispatch, view) => {
		const { selection } = state;
		if (!selection.empty || view?.composing) {
			return false;
		}
		const boundary = adjacentBoundary(selection.$from, direction);
		if (!boundary) {
			return false;
		}
		// Don't let the base keymap join backward into the hidden identity marker.
		if (!boundary.isHead) {
			dispatch?.(state.tr.delete(boundary.from, boundary.to).scrollIntoView());
		}
		return true;
	};
}

function extendAcrossBoundary(direction: Direction): Command {
	return (state, dispatch, view) => {
		const { selection } = state;
		if (!(selection instanceof TextSelection) || view?.composing) {
			return false;
		}
		const boundary = adjacentBoundary(selection.$head, direction);
		if (!boundary || boundary.isHead) {
			return false;
		}
		const farEdge = direction < 0 ? boundary.from : boundary.to;
		const target = Selection.findFrom(state.doc.resolve(farEdge), direction, true);
		if (!target) {
			return false;
		}
		// Move only the head across the marker. Leave movement within text to the browser.
		const extended = TextSelection.create(state.doc, selection.anchor, target.head);
		dispatch?.(state.tr.setSelection(extended).scrollIntoView());
		return true;
	};
}

export function copyAuthoredSlice(slice: Slice): Slice {
	const blocks: Node[] = [];
	slice.content.forEach((node) => {
		if (node.type !== boundaryType) {
			blocks.push(node);
		}
	});
	if (blocks.length === slice.content.childCount) {
		return slice;
	}
	// The marker is a leaf, so removing it cannot remove an open level on either side.
	return new Slice(Fragment.fromArray(blocks), slice.openStart, slice.openEnd);
}

export function prepareManuscriptTrialPaste(state: EditorState, slice: Slice): Transaction | null {
	const { selection } = state;
	if (
		!(selection instanceof TextSelection) ||
		selection.$from.parent.type !== schema.nodes.paragraph ||
		selection.$to.parent.type !== schema.nodes.paragraph ||
		!slice.size
	) {
		return null;
	}
	let dividers = 0;
	let hasExplicitBreak = false;
	state.doc.nodesBetween(selection.from, selection.to, (node) => {
		if (node.type === boundaryType) {
			dividers++;
		}
		if (node.type === schema.nodes.pageEnd) {
			hasExplicitBreak = true;
		}
	});
	let supported = true;
	slice.content.forEach((block) => {
		if (
			!block.isText &&
			block.type !== schema.nodes.paragraph &&
			block.type !== schema.nodes.heading
		) {
			supported = false;
		}
	});
	if (dividers > 1 || hasExplicitBreak || !supported) {
		return null;
	}
	// Use an exact replacement. The normal paste fitter may widen the range or drop content.
	const tr = state.tr;
	const result = tr.maybeStep(new ReplaceStep(selection.from, selection.to, slice));
	if (result.failed || boundaryCount(tr.doc) !== boundaryCount(state.doc) - dividers) {
		return null;
	}
	const caret = tr.doc.resolve(selection.from + slice.size);
	return tr.setSelection(Selection.near(caret, -1)).scrollIntoView();
}

function boundaryCount(doc: Node): number {
	let count = 0;
	doc.forEach((block) => {
		if (block.type === boundaryType) {
			count++;
		}
	});
	return count;
}

const chapterMove = 'manuscript-chapter-move';

type ChapterSpan = { id: string; from: number; to: number };

function chapterSpans(doc: Node): ChapterSpan[] {
	const spans: ChapterSpan[] = [];
	let current: ChapterSpan | undefined;
	doc.forEach((node, offset) => {
		if (node.type === boundaryType) {
			if (current) {
				current.to = offset;
			}
			current = { id: node.attrs.nextId, from: offset, to: doc.content.size };
			spans.push(current);
		}
	});
	return spans;
}

export function moveManuscriptChapter(
	state: EditorState,
	sourceId: string,
	destinationId: string,
	placement: 'before' | 'after',
): Transaction | undefined {
	const { doc, selection } = state;
	const spans = chapterSpans(doc);
	const sourceIndex = spans.findIndex(({ id }) => id === sourceId);
	const destinationIndex = spans.findIndex(({ id }) => id === destinationId);
	if (sourceIndex < 0 || destinationIndex < 0 || sourceIndex === destinationIndex) {
		return;
	}
	const insertIndex = destinationIndex + (placement === 'after' ? 1 : 0);
	const movedIndex = insertIndex - (sourceIndex < insertIndex ? 1 : 0);
	if (movedIndex === sourceIndex) {
		return;
	}
	const source = spans[sourceIndex];
	const slot = spans[movedIndex];
	const forward = sourceIndex < movedIndex;
	const from = forward ? source.from : slot.from;
	const to = forward ? slot.to : source.to;
	const moved = doc.content.cut(source.from, source.to);
	const between = forward ? doc.content.cut(source.to, to) : doc.content.cut(from, source.from);
	const replacement = forward ? between.append(moved) : moved.append(between);
	const movedFrom = forward ? from + between.size : from;
	const tr = state.tr.replaceWith(from, to, replacement).setMeta(chapterMove, true);
	const insideSource = selection.from > source.from && selection.to <= source.to;
	if (insideSource && selection instanceof TextSelection) {
		const shift = movedFrom - source.from;
		tr.setSelection(TextSelection.create(tr.doc, selection.anchor + shift, selection.head + shift));
	} else if (insideSource && selection instanceof NodeSelection) {
		tr.setSelection(NodeSelection.create(tr.doc, movedFrom + selection.from - source.from));
	} else {
		const bodyStart = movedFrom + moved.firstChild!.nodeSize;
		const movedTo = movedFrom + moved.size;
		const target = Selection.findFrom(tr.doc.resolve(bodyStart), 1, true);
		// A chapter containing only explicit breaks has no text position.
		const fallback = bodyStart < movedTo ? bodyStart : movedFrom;
		const movedSelection =
			target && target.head < movedTo ? target : NodeSelection.create(tr.doc, fallback);
		tr.setSelection(movedSelection);
	}
	return tr.scrollIntoView();
}

function retainChapterHead(state: EditorState, tr: Transaction): void {
	const head = state.doc.firstChild;
	if (
		!head ||
		!state.doc.attrs.explicitChapterHead ||
		tr.doc.firstChild?.eq(head) ||
		isHistoryTransaction(tr) ||
		tr.getMeta(chapterMove)
	) {
		return;
	}
	// The first marker identifies the first chapter, rather than a deletable divider.
	// An ordinary replacement can consume it, but must not change that chapter's ID.
	let remaining: number | undefined;
	tr.doc.forEach((block, offset) => {
		if (block.eq(head)) {
			remaining = offset;
		}
	});
	if (remaining !== undefined) {
		tr.delete(remaining, remaining + head.nodeSize);
	}
	tr.insert(0, head);
}

export function applyManuscriptTransaction(
	state: EditorState,
	transaction: Transaction,
): EditorState {
	if (!transaction.docChanged) {
		return state.apply(transaction);
	}
	retainChapterHead(state, transaction);
	if (
		!transaction.getMeta(chapterMove) &&
		boundaryCount(state.doc) === boundaryCount(transaction.doc)
	) {
		return state.apply(transaction);
	}
	// Keep a merge or its reversal separate from adjacent typing without changing the edit itself.
	const next = state.apply(closeHistory(transaction));
	return next.apply(closeHistory(next.tr));
}

function manuscriptChapterTitle(doc: Node, chapter: Chapter): string {
	const titles = doc.attrs.chapterTitles as Readonly<Record<string, string>>;
	return Object.hasOwn(titles, chapter.id) ? titles[chapter.id] : chapter.title;
}

export function renameManuscriptChapter(
	state: EditorState,
	id: string,
	title: string,
): Transaction {
	const titles = Object.freeze({ ...state.doc.attrs.chapterTitles, [id]: title });
	return closeHistory(state.tr.setDocAttribute('chapterTitles', titles));
}

export function readManuscriptSnapshot(doc: Node, firstChapter?: Chapter) {
	const chapters: Chapter[] = [];
	const bodies = new Map<string, Node>();
	let chapter = firstChapter;
	let blocks: Node[] = [];

	function finishChapter(): void {
		if (!chapter) {
			throw new Error('The manuscript is missing its chapter identity.');
		}
		const body = blocks.length
			? authoredSchema.topNodeType.createChecked(null, blocks)
			: blankChapter();
		chapters.push({ id: chapter.id, title: manuscriptChapterTitle(doc, chapter) });
		bodies.set(chapter.id, body);
	}

	doc.forEach((block, offset) => {
		if (block.type === boundaryType) {
			if (offset !== 0 || !doc.attrs.explicitChapterHead) {
				finishChapter();
			}
			chapter = { id: block.attrs.nextId, title: block.attrs.title };
			blocks = [];
		} else {
			blocks.push(authoredSchema.nodeFromJSON(block.toJSON()));
		}
	});
	finishChapter();
	return { chapters, bodies };
}

const hideChapterHead = new Plugin({
	props: {
		decorations({ doc }) {
			if (doc.firstChild?.type !== boundaryType) {
				return null;
			}
			const head = Decoration.node(0, doc.firstChild.nodeSize, {
				hidden: '',
				'aria-hidden': 'true',
			});
			return DecorationSet.create(doc, [head]);
		},
	},
});

export function createManuscriptEditor(
	initialChapters: readonly Chapter[],
	initialBodies: ReadonlyMap<string, Node>,
	explicitChapterHead = false,
) {
	const [firstChapter] = initialChapters;
	if (!firstChapter) {
		throw new Error('The manuscript needs at least one chapter.');
	}
	const blocks: Node[] = [];
	for (const [index, chapter] of initialChapters.entries()) {
		const body = initialBodies.get(chapter.id);
		if (!body) {
			throw new Error('The manuscript needs all initial chapter bodies.');
		}
		if (index > 0 || explicitChapterHead) {
			blocks.push(boundaryType.create({ nextId: chapter.id, title: chapter.title }));
		}
		body.forEach((block) => blocks.push(schema.nodeFromJSON(block.toJSON())));
	}
	const doc = schema.topNodeType.createChecked({ explicitChapterHead }, blocks);
	const state = EditorState.create({
		doc,
		plugins: [
			...(explicitChapterHead ? [hideChapterHead] : []),
			history(),
			keymap({
				Backspace: removeAdjacentBoundary(-1),
				Delete: removeAdjacentBoundary(1),
				'Shift-ArrowLeft': extendAcrossBoundary(-1),
				'Shift-ArrowRight': extendAcrossBoundary(1),
				'Mod-b': toggleMark(schema.marks.bold),
				'Mod-i': toggleMark(schema.marks.italic),
				'Mod-z': undo,
				'Shift-Mod-z': redo,
				'Mod-y': redo,
			}),
			keymap(baseKeymap),
		],
	});
	return { state, snapshot: (current: Node) => readManuscriptSnapshot(current, firstChapter) };
}
