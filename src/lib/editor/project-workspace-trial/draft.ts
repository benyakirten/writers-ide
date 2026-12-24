import { baseKeymap } from 'prosemirror-commands';
import { keymap } from 'prosemirror-keymap';
import { Schema, type Node } from 'prosemirror-model';
import { EditorState } from 'prosemirror-state';
import { marks } from '../prosemirror/view/marks';
import { nodes } from '../prosemirror/view/nodes';
import { schema as pageSchema } from '../prosemirror/view/schema';
import { sampleChapterSix, sampleProject } from './sample';

const authoredSchema = new Schema({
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

export function createSampleDraft(): EditorState {
	const types = authoredSchema.nodes;
	const blocks = sampleProject.blocks.map((block) => {
		if (block.kind === 'page-break') {
			return types.pageEnd.create();
		}
		const text = authoredSchema.text(block.text);
		return block.kind === 'heading'
			? types.heading.create({ level: 2 }, text)
			: types.paragraph.create(null, text);
	});
	const doc = types.doc.create(null, blocks);
	return createChapterDraft(doc);
}

export function createSampleChapterSix(): Node {
	const types = authoredSchema.nodes;
	const heading = types.heading.create({ level: 2 }, authoredSchema.text(sampleChapterSix.heading));
	const paragraph = types.paragraph.create(null, authoredSchema.text(sampleChapterSix.paragraph));
	return types.doc.create(null, [heading, paragraph]);
}

export function createChapterDraft(doc: Node): EditorState {
	return EditorState.create({ doc, plugins: [keymap(baseKeymap)] });
}

export function decodeAuthoredChapter(document: string): Node {
	const json: unknown = JSON.parse(document);
	const doc = authoredSchema.nodeFromJSON(json);
	if (doc.type !== authoredSchema.topNodeType) {
		throw new Error('The saved chapter must have a document root.');
	}
	doc.check();
	return doc;
}

export function createPreviewState(draft: Node): EditorState {
	const blocks: Node[] = [];
	draft.forEach((block) => blocks.push(pageSchema.nodeFromJSON(block.toJSON())));
	const page = pageSchema.nodes.page.create({ index: 0 }, blocks);
	const doc = pageSchema.nodes.doc.create(null, page);
	return EditorState.create({ doc });
}
