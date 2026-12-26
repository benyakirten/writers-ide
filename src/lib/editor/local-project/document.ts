import { baseKeymap, setBlockType, toggleMark } from 'prosemirror-commands';
import { history, redo, undo } from 'prosemirror-history';
import { keymap } from 'prosemirror-keymap';
import { Schema, type Node } from 'prosemirror-model';
import { EditorState, Selection, type Command } from 'prosemirror-state';
import { canSplit } from 'prosemirror-transform';
import { marks } from '../prosemirror/view/marks';
import { nodes } from '../prosemirror/view/nodes';
import { schema as pageSchema } from '../prosemirror/view/schema';

export const authoredSchema = new Schema({
	nodes: {
		doc: { content: 'block+' },
		paragraph: {
			content: 'inline*',
			group: 'block',
			parseDOM: [{ tag: 'p' }],
			toDOM: () => ['p', 0],
		},
		heading: nodes.heading,
		text: nodes.text,
		pageEnd: {
			...nodes.pageEnd,
			parseDOM: [{ tag: 'hr[data-authored-page-break]' }],
			toDOM: () => ['hr', { 'data-authored-page-break': '', 'aria-label': 'Explicit page break' }],
		},
	},
	marks: { bold: marks.bold, italic: marks.italic },
});

export function blankChapter(): Node {
	return authoredSchema.nodes.doc.create(null, authoredSchema.nodes.paragraph.create());
}

export function decodeChapter(document: string): Node {
	const json: unknown = JSON.parse(document);
	const doc = authoredSchema.nodeFromJSON(json);
	if (doc.type !== authoredSchema.topNodeType) {
		throw new Error('The saved chapter does not have a document root.');
	}
	doc.check();
	return doc;
}

export const paragraph = setBlockType(authoredSchema.nodes.paragraph);
export const heading = setBlockType(authoredSchema.nodes.heading, { level: 2 });
export const bold = toggleMark(authoredSchema.marks.bold);
export const italic = toggleMark(authoredSchema.marks.italic);

export const insertPageBreak: Command = (state, dispatch) => {
	const tr = state.tr.deleteSelection();
	const { $from } = tr.selection;
	let boundary = $from.pos;
	if ($from.depth === 1) {
		if ($from.parentOffset === 0) {
			boundary = $from.before();
		} else if ($from.parentOffset === $from.parent.content.size) {
			boundary = $from.after();
		} else {
			if (!canSplit(tr.doc, boundary)) {
				return false;
			}
			tr.split(boundary);
			boundary++;
		}
	}
	const pageBreak = authoredSchema.nodes.pageEnd.create();
	tr.insert(boundary, pageBreak);
	const afterBreak = boundary + pageBreak.nodeSize;
	if (afterBreak === tr.doc.content.size) {
		tr.insert(afterBreak, authoredSchema.nodes.paragraph.create());
	}
	tr.setSelection(Selection.near(tr.doc.resolve(afterBreak), 1));
	dispatch?.(tr.scrollIntoView());
	return true;
};

export function createEditorState(doc: Node): EditorState {
	return EditorState.create({
		doc,
		plugins: [
			history(),
			keymap({ 'Mod-b': bold, 'Mod-i': italic, 'Mod-z': undo, 'Shift-Mod-z': redo, 'Mod-y': redo }),
			keymap(baseKeymap),
		],
	});
}

export function createPreviewState(draft: Node): EditorState {
	const blocks: Node[] = [];
	draft.forEach((block) => blocks.push(pageSchema.nodeFromJSON(block.toJSON())));
	const page = pageSchema.nodes.page.create({ index: 0 }, blocks);
	const doc = pageSchema.nodes.doc.create(null, page);
	return EditorState.create({ doc });
}
