import { baseKeymap } from 'prosemirror-commands';
import { closeHistory, history, redo, undo } from 'prosemirror-history';
import { keymap } from 'prosemirror-keymap';
import { Schema, type Node } from 'prosemirror-model';
import { EditorState, type Command } from 'prosemirror-state';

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

function removeAdjacentBoundary(direction: -1 | 1): Command {
	return (state, dispatch, view) => {
		const { selection } = state;
		const { $from } = selection;
		if (!selection.empty || $from.depth !== 1 || view?.composing) {
			return false;
		}
		const atEdge =
			direction < 0 ? $from.parentOffset === 0 : $from.parentOffset === $from.parent.content.size;
		if (!atEdge) {
			return false;
		}
		const edge = direction < 0 ? $from.before() : $from.after();
		const $edge = state.doc.resolve(edge);
		const neighbor = direction < 0 ? $edge.nodeBefore : $edge.nodeAfter;
		if (neighbor?.type !== schema.nodes.chapterBoundary) {
			return false;
		}
		const from = direction < 0 ? edge - neighbor.nodeSize : edge;
		dispatch?.(closeHistory(state.tr.delete(from, from + neighbor.nodeSize)).scrollIntoView());
		return true;
	};
}

export function createBoundaryFixture(): EditorState {
	const { paragraph, pageEnd, chapterBoundary } = schema.nodes;
	const left = schema.text('Keep this left; cut here', [schema.marks.bold.create()]);
	const right = schema.text('cut here; keep this right', [schema.marks.italic.create()]);
	const doc = schema.topNodeType.create(null, [
		paragraph.create(null, left),
		chapterBoundary.create({ nextId: 'chapter-two', nextTitle: 'Chapter Two' }),
		paragraph.create(null, right),
		pageEnd.create(),
		paragraph.create(null, schema.text('After the explicit break.')),
	]);
	return EditorState.create({
		doc,
		plugins: [
			history(),
			keymap({
				Backspace: removeAdjacentBoundary(-1),
				Delete: removeAdjacentBoundary(1),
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
