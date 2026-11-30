import { Schema } from 'prosemirror-model';
import { EditorState } from 'prosemirror-state';
import { history, undo, redo } from 'prosemirror-history';
import { keymap } from 'prosemirror-keymap';
import { baseKeymap, toggleMark } from 'prosemirror-commands';

const schema = new Schema({
	nodes: {
		doc: { content: 'paragraph+' },
		paragraph: {
			content: 'text*',
			group: 'block',
			toDOM: () => ['p', 0],
			parseDOM: [{ tag: 'p' }],
		},
		text: { group: 'inline' },
	},
	marks: { strong: { toDOM: () => ['strong', 0], parseDOM: [{ tag: 'strong' }] } },
});

// The application owns document and history across presentation and activation lifetimes.
export class FixtureDocument {
	state = EditorState.create({
		schema,
		doc: schema.node('doc', null, [schema.node('paragraph', null, schema.text('Manuscript'))]),
		plugins: [
			history(),
			keymap({ 'Mod-b': toggleMark(schema.marks.strong), 'Mod-z': undo, 'Mod-Shift-z': redo }),
			keymap(baseKeymap),
		],
	});
}
export function createDocument() {
	return new FixtureDocument();
}
