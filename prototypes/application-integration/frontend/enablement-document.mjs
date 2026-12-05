import { Schema } from 'prosemirror-model';
import { EditorState, TextSelection } from 'prosemirror-state';
import { EditorView } from 'prosemirror-view';
import { history, undo, redo, closeHistory } from 'prosemirror-history';

const schema = new Schema({
	nodes: {
		doc: { content: 'paragraph+' },
		paragraph: { content: 'text*', toDOM: () => ['p', 0] },
		text: { group: 'inline' },
	},
	marks: { strong: { toDOM: () => ['strong', 0] } },
});

// Application-owned document/history, independent of every component activation.
export function createDocument(parent, label) {
	let state = EditorState.create({
		schema,
		doc: schema.node('doc', null, [schema.node('paragraph', null, schema.text('Manuscript'))]),
		plugins: [history()],
	});
	const view = new EditorView(parent, {
		state,
		attributes: { 'aria-label': label },
		dispatchTransaction(transaction) {
			state = state.apply(transaction);
			view.updateState(state);
		},
	});
	const dispatch = (transaction) => view.dispatch(transaction);
	function snapshot() {
		return {
			document: state.doc.toJSON(),
			selection: state.selection.toJSON(),
			text: state.doc.textContent,
		};
	}
	return {
		snapshot,
		edit() {
			view.dispatch(closeHistory(state.tr).insertText(' retained', state.doc.content.size - 1));
			view.dispatch(closeHistory(state.tr).addMark(1, 5, schema.marks.strong.create()));
			view.dispatch(state.tr.setSelection(TextSelection.create(state.doc, 2, 5)));
			return snapshot();
		},
		undoRedo() {
			const before = state.doc.toJSON();
			const undone = undo(state, dispatch);
			const withoutMark = state.doc.toJSON();
			const redone = redo(state, dispatch);
			return { before, undone, withoutMark, redone, after: state.doc.toJSON() };
		},
		dispose: () => view.destroy(),
	};
}
