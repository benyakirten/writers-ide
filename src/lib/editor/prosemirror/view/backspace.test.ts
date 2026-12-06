import { describe, expect, it } from 'vitest';
import type { Node } from 'prosemirror-model';
import { baseKeymap, chainCommands } from 'prosemirror-commands';
import { history, redo, undo } from 'prosemirror-history';
import { keymap } from 'prosemirror-keymap';
import {
	AllSelection,
	EditorState,
	NodeSelection,
	TextSelection,
	type Transaction,
} from 'prosemirror-state';
import { EditorView } from 'prosemirror-view';
import { backspace, backspaceKeymap } from './backspace';
import { normalizePageIndexes } from './page-indexes';
import { schema } from './schema';

function paragraph(text = '', attrs: Record<string, unknown> = { indent: 0 }) {
	return schema.node('paragraph', attrs, text ? schema.text(text) : undefined);
}

function page(...blocks: Node[]) {
	return schema.node('page', null, blocks);
}

function setup(pages: Node[], pageIndex = 0, blockIndex = 0, offset = 0) {
	const doc = schema.node('doc', null, pages);
	let position = 2 + offset;
	for (let index = 0; index < pageIndex; index++) {
		position += pages[index].nodeSize;
	}
	for (let index = 0; index < blockIndex; index++) {
		position += pages[pageIndex].child(index).nodeSize;
	}
	let state = EditorState.create({
		doc,
		selection: TextSelection.create(doc, position),
		plugins: [history()],
	});
	const transactions: Transaction[] = [];
	function dispatch(tr: Transaction) {
		tr.doc.check();
		transactions.push(tr);
		state = state.apply(tr);
	}
	return {
		get state() {
			return state;
		},
		dispatch,
		transactions,
		run: () => backspace(state, dispatch),
	};
}

function expectCaret(state: EditorState, textBefore: string) {
	expect(state.selection.empty).toBe(true);
	expect(state.selection.$from.parent.isTextblock).toBe(true);
	const text = state.doc.textBetween(0, state.selection.from, '', '');
	expect(text).toBe(textBefore);
}

function expectUndoRedo(editor: ReturnType<typeof setup>, before: Node, after: Node) {
	expect(undo(editor.state, editor.dispatch)).toBe(true);
	expect(editor.state.doc.eq(before)).toBe(true);
	expect(redo(editor.state, editor.dispatch)).toBe(true);
	expect(editor.state.doc.eq(after)).toBe(true);
}

describe('app-owned Backspace', () => {
	for (const text of ['', 'Do not delete this.']) {
		it(`reduces indentation one level without losing ${text ? 'text' : 'an empty paragraph'}`, () => {
			const editor = setup([page(paragraph('Earlier'), paragraph(text, { indent: 2 }))], 0, 1);
			const before = editor.state.doc;
			expect(editor.run()).toBe(true);
			expect(editor.state.doc.child(0).child(1).attrs.indent).toBe(1);
			expect(editor.state.doc.textContent).toBe(before.textContent);
			expect(editor.state.selection.from).toBe(11);
			expect(editor.run()).toBe(true);
			expect(editor.state.doc.child(0).child(1).attrs.indent).toBe(0);
			expect(editor.state.doc.textContent).toBe(before.textContent);
			expect(editor.run()).toBe(false);
			expectUndoRedo(editor, before, editor.state.doc);
		});
	}

	it('preserves paragraph attributes, marks and explicit typing marks while outdenting', () => {
		const marked = schema.node('paragraph', { indent: 1, align: 'right' }, [
			schema.text('Bold', [schema.mark('bold')]),
		]);
		const editor = setup([page(marked)]);
		editor.dispatch(editor.state.tr.setStoredMarks([schema.mark('italic')]));
		expect(editor.run()).toBe(true);
		expect(editor.state.doc.firstChild!.firstChild!.attrs).toMatchObject({
			indent: 0,
			align: 'right',
		});
		expect(editor.state.doc.firstChild!.firstChild!.firstChild!.marks[0].type.name).toBe('bold');
		expect(editor.state.storedMarks?.[0].type.name).toBe('italic');
	});

	it('outdents before handling a page boundary and falls through at the document start', () => {
		const editor = setup([page(paragraph('First')), page(paragraph('Second', { indent: 1 }))], 1);
		expect(editor.run()).toBe(true);
		expect(editor.state.doc.childCount).toBe(2);
		expect(editor.state.doc.textContent).toBe('FirstSecond');
		const first = setup([page(paragraph('First'))]);
		expect(first.run()).toBe(false);
		expect(first.transactions).toHaveLength(0);
	});

	it('joins distinct paragraphs across automatic pages without deleting text or later blocks', () => {
		const left = schema.node('paragraph', { indent: 1 }, [
			schema.text('Left', [schema.mark('bold')]),
		]);
		const right = schema.node('paragraph', { indent: 0 }, [
			schema.text('Right', [schema.mark('italic')]),
		]);
		const editor = setup(
			[page(paragraph('Earlier'), left), page(right, paragraph('Later')), page(paragraph('Final'))],
			1,
		);
		const before = editor.state.doc;
		const originalCaret = editor.state.selection.from;
		expect(backspace(editor.state)).toBe(true);
		expect(editor.transactions).toHaveLength(0);
		expect(editor.run()).toBe(true);
		expect(editor.state.doc.textContent).toBe('EarlierLeftRightLaterFinal');
		expect(editor.state.doc.childCount).toBe(2);
		const joined = editor.state.doc.child(0).child(1);
		expect(joined.textContent).toBe('LeftRight');
		expect(joined.child(0).marks[0].type.name).toBe('bold');
		expect(joined.child(1).marks[0].type.name).toBe('italic');
		expectCaret(editor.state, 'EarlierLeft');
		const tr = editor.transactions[0];
		expect(tr.mapping.map(originalCaret)).toBe(editor.state.selection.from);
		expect(tr.steps).toHaveLength(2);
		expectUndoRedo(editor, before, editor.state.doc);
		expectCaret(editor.state, 'EarlierLeft');
	});

	for (const character of ['x', '😀', 'e\u0301', '👩‍👩‍👧‍👦', '🇫🇷']) {
		it(`deletes the preceding Unicode character ${character} at a peer boundary`, () => {
			const left = schema.node('paragraph', { indent: 1 }, [
				schema.text('Keep', [schema.mark('bold')]),
				schema.text(character, [schema.mark('italic')]),
			]);
			const right = schema.node('paragraph', { indent: 0, peer: true }, [
				schema.text('Next', [schema.mark('bold')]),
			]);
			const editor = setup([page(left), page(right, paragraph('Later'))], 1);
			const before = editor.state.doc;
			expect(editor.run()).toBe(true);
			expect(editor.state.doc.textContent).toBe('KeepNextLater');
			expect(editor.state.doc.firstChild!.firstChild!.firstChild!.marks[0].type.name).toBe('bold');
			expectCaret(editor.state, 'Keep');
			expectUndoRedo(editor, before, editor.state.doc);
		});
	}

	for (const [left, right] of [
		['\ud83d', '\ude00'],
		['e', '\u0301'],
		['👩‍', '👩‍👧‍👦'],
	]) {
		it(`does not leave part of a Unicode character when pagination split ${left + right}`, () => {
			const head = schema.node('paragraph', { indent: 0 }, [
				schema.text('Keep'),
				schema.text(left, [schema.mark('bold')]),
			]);
			const peer = schema.node('paragraph', { indent: 0, peer: true }, [
				schema.text(right, [schema.mark('italic')]),
				schema.text('Next'),
			]);
			const editor = setup([page(head), page(peer)], 1);
			const before = editor.state.doc;
			expect(editor.run()).toBe(true);
			expect(editor.state.doc.textContent).toBe('KeepNext');
			expectCaret(editor.state, 'Keep');
			expectUndoRedo(editor, before, editor.state.doc);
		});
	}

	it('segments characters across mark boundaries and deletes inline atoms as units', () => {
		const left = schema.node('paragraph', { indent: 0 }, [
			schema.text('Keep'),
			schema.text('e', [schema.mark('bold')]),
			schema.text('\u0301', [schema.mark('italic')]),
		]);
		const editor = setup([page(left), page(paragraph('Next', { indent: 0, peer: true }))], 1);
		expect(editor.run()).toBe(true);
		expect(editor.state.doc.textContent).toBe('KeepNext');
		const image = schema.node('image', { src: 'test.png' });
		const atom = setup(
			[
				page(schema.node('paragraph', { indent: 0 }, [schema.text('Keep'), image])),
				page(paragraph('Next', { indent: 0, peer: true })),
			],
			1,
		);
		expect(atom.run()).toBe(true);
		expect(atom.state.doc.textContent).toBe('KeepNext');
		expect(atom.state.doc.firstChild!.firstChild!.childCount).toBe(1);
	});

	for (const type of ['image', 'inlineBreak']) {
		it(`does not delete a following ${type} grouped with a Unicode Prepend character`, () => {
			const atom = schema.node(type, type === 'image' ? { src: 'keep.png' } : undefined);
			const right = schema.node('paragraph', { indent: 0, peer: true }, [
				atom,
				schema.text('Next'),
			]);
			const editor = setup([page(paragraph('Keep\u0600')), page(right)], 1);
			const before = editor.state.doc;
			expect(editor.run()).toBe(true);
			const joined = editor.state.doc.firstChild!.firstChild!;
			expect(joined.textContent).toBe('KeepNext');
			expect(joined.childCount).toBe(3);
			expect(joined.child(1).eq(atom)).toBe(true);
			expectCaret(editor.state, 'Keep');
			expectUndoRedo(editor, before, editor.state.doc);
		});
	}

	for (const acrossPages of [false, true]) {
		it(`removes an explicit page break ${acrossPages ? 'across pages' : 'within a page'} without joining authored paragraphs`, () => {
			const end = schema.node('pageEnd');
			const pages = acrossPages
				? [page(paragraph('Before'), end), page(paragraph('After'))]
				: [page(paragraph('Before'), end, paragraph('After'))];
			const editor = setup(pages, acrossPages ? 1 : 0, acrossPages ? 0 : 2);
			const before = editor.state.doc;
			expect(editor.run()).toBe(true);
			expect(editor.state.doc.childCount).toBe(1);
			expect(editor.state.doc.firstChild!.childCount).toBe(2);
			expect(editor.state.doc.textContent).toBe('BeforeAfter');
			expectCaret(editor.state, 'Before');
			expectUndoRedo(editor, before, editor.state.doc);
		});
	}

	it('removes a break-only preceding page without creating filler blocks', () => {
		const editor = setup([page(schema.node('pageEnd')), page(paragraph('Keep'))], 1);
		expect(editor.run()).toBe(true);
		expect(editor.state.doc.childCount).toBe(1);
		expect(editor.state.doc.firstChild!.childCount).toBe(1);
		expect(editor.state.doc.textContent).toBe('Keep');
		expectCaret(editor.state, '');
	});

	for (const peer of [false, true]) {
		it(`removes an empty final page (${peer ? 'peer' : 'separate paragraph'}) but keeps a valid final block`, () => {
			const editor = setup([page(paragraph('Keep')), page(paragraph('', { indent: 0, peer }))], 1);
			expect(editor.run()).toBe(true);
			expect(editor.state.doc.childCount).toBe(1);
			expect(editor.state.doc.textContent).toBe(peer ? 'Kee' : 'Keep');
			expectCaret(editor.state, peer ? 'Kee' : 'Keep');
			const empty = setup([page(paragraph()), page(paragraph('', { indent: 0, peer }))], 1);
			expect(empty.run()).toBe(true);
			expect(empty.state.doc.childCount).toBe(1);
			expect(empty.state.doc.firstChild!.childCount).toBe(1);
			expect(empty.run()).toBe(false);
		});
	}

	it('does not remove a populated following page when its first paragraph is empty', () => {
		const editor = setup([page(paragraph('Keep')), page(paragraph(), paragraph('Also keep'))], 1);
		expect(editor.run()).toBe(true);
		expect(editor.state.doc.textContent).toBe('KeepAlso keep');
		expect(editor.state.doc.firstChild!.childCount).toBe(2);
	});

	it('leaves ranges, node selections, document selections, nested blocks and interior carets untouched', () => {
		const editor = setup([page(paragraph('First'), paragraph('Second', { indent: 2 }))], 0, 1);
		for (const selection of [
			TextSelection.create(editor.state.doc, 2, 12),
			TextSelection.create(editor.state.doc, 12, 2),
			NodeSelection.create(editor.state.doc, 1),
			new AllSelection(editor.state.doc),
		]) {
			editor.dispatch(editor.state.tr.setSelection(selection));
			const count = editor.transactions.length;
			expect(editor.run()).toBe(false);
			expect(editor.transactions).toHaveLength(count);
		}
		const nested = setup(
			[page(schema.node('blockquote', null, [paragraph('Nested', { indent: 1 })]))],
			0,
			0,
			1,
		);
		expect(nested.run()).toBe(false);
		const interior = setup([page(paragraph('Text', { indent: 1 }))], 0, 0, 1);
		expect(interior.run()).toBe(false);
		const unsupported = setup(
			[page(schema.node('blockquote', null, [paragraph('Nested')])), page(paragraph('Keep'))],
			1,
		);
		expect(unsupported.run()).toBe(false);
	});

	it('uses ordinary paragraph joining at zero indent after the first press', () => {
		for (const text of ['', 'Second']) {
			const editor = setup([page(paragraph('First'), paragraph(text, { indent: 1 }))], 0, 1);
			const command = chainCommands(backspace, baseKeymap.Backspace);
			expect(command(editor.state, editor.dispatch)).toBe(true);
			expect(editor.state.doc.firstChild!.childCount).toBe(2);
			expect(command(editor.state, editor.dispatch)).toBe(true);
			expect(editor.state.doc.firstChild!.childCount).toBe(1);
			expect(editor.state.doc.textContent).toBe('First' + text);
			expectCaret(editor.state, 'First');
		}
	});

	it('preserves the sole empty page and paragraph at zero indentation', () => {
		const editor = setup([page(paragraph())]);
		const before = editor.state.doc;
		const command = chainCommands(backspace, baseKeymap.Backspace);
		expect(command(editor.state, editor.dispatch)).toBe(false);
		expect(editor.state.doc.eq(before)).toBe(true);
		expect(editor.transactions).toHaveLength(0);
	});

	it('leaves cross-page noncollapsed selections to ordinary deletion', () => {
		const editor = setup([page(paragraph('First')), page(paragraph('Second', { indent: 1 }))]);
		const end = editor.state.doc.content.size - 2;
		for (const [anchor, head] of [
			[2, end],
			[end, 2],
		]) {
			editor.dispatch(
				editor.state.tr.setSelection(TextSelection.create(editor.state.doc, anchor, head)),
			);
			const before = editor.state;
			expect(editor.run()).toBe(false);
			expect(editor.state).toBe(before);
		}
	});

	it('keeps ordinary range deletion in the base command chain', () => {
		const editor = setup([page(paragraph('First'), paragraph('Second', { indent: 2 }))]);
		editor.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 3, 5)));
		const command = chainCommands(backspace, baseKeymap.Backspace);
		expect(command(editor.state, editor.dispatch)).toBe(true);
		expect(editor.state.doc.textContent).toBe('FstSecond');
		expect(editor.state.doc.firstChild!.child(1).attrs.indent).toBe(2);
	});

	it('supports undo after mapped automatic layout steps and page-index normalization', () => {
		const editor = setup([page(paragraph('Left')), page(paragraph('Right'))], 1);
		expect(editor.run()).toBe(true);
		const joined = editor.state.doc;
		const tr = editor.state.tr.split(4, 2, [
			{ type: schema.nodes.page },
			{ type: schema.nodes.paragraph, attrs: { indent: 0, peer: true } },
		]);
		editor.dispatch(normalizePageIndexes(tr).setMeta('addToHistory', false));
		expect(editor.state.doc.textContent).toBe('LeftRight');
		expect(undo(editor.state, editor.dispatch)).toBe(true);
		expect(editor.state.doc.textContent).toBe('LeftRight');
		expect(redo(editor.state, editor.dispatch)).toBe(true);
		expect(editor.state.doc.textContent).toBe(joined.textContent);
		expectCaret(editor.state, 'Left');
	});

	it('handles exact Backspace aliases without any formatting/provider plugin installed', () => {
		for (const key of Object.keys(backspaceKeymap)) {
			const element = document.createElement('div');
			const doc = schema.node('doc', null, [page(paragraph('Keep', { indent: 1 }))]);
			const view = new EditorView(element, {
				state: EditorState.create({
					doc,
					selection: TextSelection.create(doc, 2),
					plugins: [keymap(backspaceKeymap), keymap(baseKeymap)],
				}),
			});
			const event = new KeyboardEvent('keydown', {
				key: key === 'Ctrl-h' ? 'h' : 'Backspace',
				ctrlKey: key === 'Ctrl-h',
				shiftKey: key === 'Shift-Backspace',
			});
			expect(view.someProp('handleKeyDown', (handler) => handler(view, event))).toBe(true);
			expect(view.state.doc.firstChild!.firstChild!.attrs.indent).toBe(0);
			expect(view.state.doc.textContent).toBe('Keep');
			view.destroy();
		}
		expect(backspaceKeymap.Delete).toBeUndefined();
		expect(backspaceKeymap['Mod-Backspace']).toBeUndefined();
		expect(backspaceKeymap['Alt-Backspace']).toBeUndefined();
		expect(Boolean(backspaceKeymap['Ctrl-h'])).toBe(Boolean(baseKeymap['Ctrl-h']));
	});
});
