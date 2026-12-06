import { baseKeymap } from 'prosemirror-commands';
import { TextSelection, type Command } from 'prosemirror-state';
import { canJoin } from 'prosemirror-transform';
import type { Node } from 'prosemirror-model';

const graphemes = new Intl.Segmenter(undefined, { granularity: 'grapheme' });

function precedingCharacterRange(paragraph: Node, offset: number) {
	const last = paragraph.resolve(offset).nodeBefore;
	if (!last) {
		return null;
	}
	if (!last.isText) {
		return { from: offset - last.nodeSize, to: offset };
	}
	// Reunite text across marks/page fragments, but never let Unicode grapheme
	// grouping include an inline object on the other side of the caret.
	let start = 0;
	let end = paragraph.content.size;
	let position = 0;
	for (let index = 0; index < paragraph.childCount; index++) {
		const child = paragraph.child(index);
		if (!child.isText) {
			if (position >= offset) {
				end = position;
				break;
			}
			start = position + child.nodeSize;
		}
		position += child.nodeSize;
	}
	const text = paragraph.textBetween(start, end, '', '');
	const segment = graphemes.segment(text).containing(offset - start - 1);
	return segment
		? { from: start + segment.index, to: start + segment.index + segment.segment.length }
		: null;
}

/** Handle app-owned paragraph starts; leave other deletion to the base keymap. */
export const backspace: Command = (state, dispatch) => {
	const { selection } = state;
	if (!(selection instanceof TextSelection) || !selection.empty) {
		return false;
	}
	const { $from } = selection;
	if (
		$from.depth !== 2 ||
		$from.parent.type.name !== 'paragraph' ||
		$from.node(1).type.name !== 'page' ||
		$from.parentOffset !== 0
	) {
		return false;
	}

	const paragraph = $from.parent;
	if (paragraph.attrs.indent > 0) {
		if (dispatch) {
			const attrs = { ...paragraph.attrs, indent: paragraph.attrs.indent - 1 };
			const tr = state.tr.setNodeMarkup($from.before(2), undefined, attrs);
			dispatch(tr.setStoredMarks(state.storedMarks).scrollIntoView());
		}
		return true;
	}

	const blockStart = $from.before(2);
	const pageStart = $from.before(1);
	const firstBlock = $from.index(1) === 0;
	const previousPage = firstBlock ? state.doc.resolve(pageStart).nodeBefore : null;
	const previous = firstBlock ? previousPage?.lastChild : state.doc.resolve(blockStart).nodeBefore;
	if (!previous || (firstBlock && previousPage?.type.name !== 'page')) {
		return false;
	}

	if (previous.type.name === 'pageEnd') {
		const tr = state.tr;
		let breakEnd = blockStart;
		if (firstBlock) {
			if (!canJoin(tr.doc, pageStart)) {
				return false;
			}
			tr.join(pageStart);
			breakEnd -= 2;
		}
		tr.delete(breakEnd - previous.nodeSize, breakEnd);
		if (dispatch) {
			dispatch(tr.scrollIntoView());
		}
		return true;
	}

	if (!firstBlock || previous.type.name !== 'paragraph' || !canJoin(state.doc, pageStart)) {
		return false;
	}

	const tr = state.tr.join(pageStart);
	const paragraphBoundary = blockStart - 2;
	if (!canJoin(tr.doc, paragraphBoundary)) {
		return false;
	}
	tr.join(paragraphBoundary);
	const caret = paragraphBoundary - 1;
	if (paragraph.attrs.peer === true) {
		const $caret = tr.doc.resolve(caret);
		const range = precedingCharacterRange($caret.parent, $caret.parentOffset);
		if (range) {
			const start = $caret.start();
			tr.delete(start + range.from, start + range.to);
		}
	}
	if (dispatch) {
		dispatch(tr.scrollIntoView());
	}
	return true;
};

// ProseMirror matches complete key names. Do not intercept word/line deletion.
export const backspaceKeymap: Record<string, Command> = {
	Backspace: backspace,
	'Shift-Backspace': backspace,
};
if (baseKeymap['Ctrl-h']) {
	backspaceKeymap['Ctrl-h'] = backspace;
}
