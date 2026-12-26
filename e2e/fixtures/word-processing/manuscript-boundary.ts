import { baseKeymap } from 'prosemirror-commands';
import { closeHistory, history, redo, undo } from 'prosemirror-history';
import { keymap } from 'prosemirror-keymap';
import { Schema, type Node, type ResolvedPos } from 'prosemirror-model';
import { EditorState, TextSelection, type Command } from 'prosemirror-state';

const schema = new Schema({
	nodes: {
		doc: { content: 'block+' },
		paragraph: {
			group: 'block',
			content: 'inline*',
			parseDOM: [{ tag: 'p' }],
			toDOM: () => ['p', 0],
		},
		text: { group: 'inline' },
		pageEnd: { group: 'block', toDOM: () => ['hr', { 'aria-label': 'Explicit page break' }] },
		chapterBoundary: {
			group: 'block',
			selectable: false,
			attrs: { nextId: {}, nextTitle: {} },
			toDOM: () => [
				'div',
				{
					'data-chapter-boundary': '',
					role: 'separator',
					'aria-label': 'Chapter boundary',
					title: 'Chapter boundary · Delete to merge chapters',
				},
			],
		},
	},
	marks: {
		bold: { parseDOM: [{ tag: 'strong' }], toDOM: () => ['strong', 0] },
		italic: { parseDOM: [{ tag: 'em' }], toDOM: () => ['em', 0] },
	},
});

function adjacentBoundary(position: ResolvedPos, direction: -1 | 1) {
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
	if (neighbor?.type !== schema.nodes.chapterBoundary) {
		return null;
	}
	const from = direction < 0 ? edge - neighbor.nodeSize : edge;
	return { from, to: from + neighbor.nodeSize };
}

function extendAcrossBoundary(direction: -1 | 1): Command {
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
		const resolved = state.doc.resolve(farEdge);
		const next = direction < 0 ? resolved.nodeBefore : resolved.nodeAfter;
		if (!next?.isTextblock) {
			return false;
		}
		// Some browsers collapse the range when moving across the non-editable marker.
		// Move just the head to the adjacent text edge; leave movement inside text to the browser.
		const head = farEdge + direction;
		const extended = TextSelection.create(state.doc, selection.anchor, head);
		dispatch?.(state.tr.setSelection(extended).scrollIntoView());
		return true;
	};
}

function removeAdjacentBoundary(direction: -1 | 1): Command {
	return (state, dispatch, view) => {
		const { selection } = state;
		if (!selection.empty || view?.composing) {
			return false;
		}
		const boundary = adjacentBoundary(selection.$from, direction);
		if (!boundary) {
			return false;
		}
		dispatch?.(closeHistory(state.tr.delete(boundary.from, boundary.to)).scrollIntoView());
		return true;
	};
}

function nextChapterBlocks(): Node[] {
	const { paragraph, pageEnd, chapterBoundary } = schema.nodes;
	const right = schema.text('cut here; keep this right', [schema.marks.italic.create()]);
	return [
		chapterBoundary.create({ nextId: 'chapter-two', nextTitle: 'Chapter Two' }),
		paragraph.create(null, right),
		pageEnd.create(),
		paragraph.create(null, schema.text('After the explicit break.')),
	];
}

export function createBoundaryFixture(): EditorState {
	const left = schema.text('Keep this left; cut here', [schema.marks.bold.create()]);
	const paragraph = schema.nodes.paragraph.create(null, left);
	const doc = schema.topNodeType.create(null, [paragraph, ...nextChapterBlocks()]);
	return createFixtureState(doc);
}

export function createSpanningParagraphFixture(includeNextChapter = false): EditorState {
	const opening = schema.text('Before dawn. ', [schema.marks.bold.create()]);
	const prose = schema.text(
		'The ferry passed the bridge in the early mist. Lights glowed along the empty quay. ' +
			'A sailor folded the map and left it on the bench. Farther out, a bell rang twice. ' +
			'The harbor grew quiet as the tide turned. A lamp burned in the window until morning. ',
	);
	const ending = schema.text('The watch ended.', [schema.marks.italic.create()]);
	const paragraph = schema.nodes.paragraph.create(null, [opening, prose, ending]);
	const blocks = includeNextChapter ? [paragraph, ...nextChapterBlocks()] : [paragraph];
	const doc = schema.topNodeType.create(null, blocks);
	return createFixtureState(doc);
}

function createFixtureState(doc: Node): EditorState {
	return EditorState.create({
		doc,
		plugins: [
			history(),
			keymap({
				Backspace: removeAdjacentBoundary(-1),
				Delete: removeAdjacentBoundary(1),
				'Shift-ArrowLeft': extendAcrossBoundary(-1),
				'Shift-ArrowRight': extendAcrossBoundary(1),
				'Mod-z': undo,
				'Mod-Shift-z': redo,
			}),
			keymap(baseKeymap),
		],
	});
}

type Chapter = { id: string; title: string; blocks: unknown[] };

export function inspectChapters(doc: Node): Chapter[] {
	let chapter: Chapter = { id: 'chapter-one', title: 'Chapter One', blocks: [] };
	const chapters = [chapter];
	doc.forEach((block) => {
		if (block.type === schema.nodes.chapterBoundary) {
			chapter = { id: block.attrs.nextId, title: block.attrs.nextTitle, blocks: [] };
			chapters.push(chapter);
		} else {
			chapter.blocks.push(block.toJSON());
		}
	});
	return chapters;
}
