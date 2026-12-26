import { baseKeymap, toggleMark } from 'prosemirror-commands';
import { closeHistory, history, redo, undo } from 'prosemirror-history';
import { keymap } from 'prosemirror-keymap';
import { Fragment, Schema, Slice, type Node, type ResolvedPos } from 'prosemirror-model';
import {
	EditorState,
	Selection,
	TextSelection,
	type Command,
	type Transaction,
} from 'prosemirror-state';
import { authoredSchema, blankChapter } from './document';
import type { Chapter } from './project';

const schema = new Schema({
	// Key title edits by chapter ID so prepending an unread chapter cannot retarget Undo.
	nodes: authoredSchema.spec.nodes
		.update('doc', {
			...authoredSchema.nodes.doc.spec,
			attrs: { chapterTitles: { default: Object.freeze({}) } },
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
	return { from, to: from + neighbor.nodeSize };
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
		dispatch?.(state.tr.delete(boundary.from, boundary.to).scrollIntoView());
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
		if (!boundary) {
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

function hasBoundary(doc: Node): boolean {
	for (let index = 0; index < doc.childCount; index++) {
		if (doc.child(index).type === boundaryType) {
			return true;
		}
	}
	return false;
}

export function applyManuscriptTransaction(
	state: EditorState,
	transaction: Transaction,
): EditorState {
	if (!transaction.docChanged || hasBoundary(state.doc) === hasBoundary(transaction.doc)) {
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

export function readManuscriptSnapshot(doc: Node, firstChapter: Chapter) {
	const chapters: Chapter[] = [];
	const bodies = new Map<string, Node>();
	let chapter = firstChapter;
	let blocks: Node[] = [];

	function finishChapter(): void {
		const body = blocks.length
			? authoredSchema.topNodeType.createChecked(null, blocks)
			: blankChapter();
		chapters.push({ id: chapter.id, title: manuscriptChapterTitle(doc, chapter) });
		bodies.set(chapter.id, body);
	}

	doc.forEach((block) => {
		if (block.type === boundaryType) {
			finishChapter();
			chapter = { id: block.attrs.nextId, title: block.attrs.title };
			blocks = [];
		} else {
			blocks.push(authoredSchema.nodeFromJSON(block.toJSON()));
		}
	});
	finishChapter();
	return { chapters, bodies };
}

export function createManuscriptEditor(
	initialChapters: readonly Chapter[],
	initialBodies: ReadonlyMap<string, Node>,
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
		if (index > 0) {
			blocks.push(boundaryType.create({ nextId: chapter.id, title: chapter.title }));
		}
		body.forEach((block) => blocks.push(schema.nodeFromJSON(block.toJSON())));
	}
	const doc = schema.topNodeType.createChecked(null, blocks);
	const state = EditorState.create({
		doc,
		plugins: [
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
