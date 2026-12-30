import { closeHistory, history, redo, redoDepth, undo, undoDepth } from 'prosemirror-history';
import type { Attrs, Node } from 'prosemirror-model';
import { EditorState, TextSelection, type Command, type Transaction } from 'prosemirror-state';
import { describe, expect, it } from 'vitest';
import { prepareParagraphDeletion } from '../../../../e2e/fixtures/word-processing/authored-project-history';
import {
	decodeMarkedContent,
	encodeMarkedContent,
	markerSchema,
} from '../../../../e2e/fixtures/word-processing/layout-marker-model';
import {
	enterMarkedBlock,
	insertLayoutFiller,
	layoutMarkerUndoRepair,
	promoteEditedFiller,
	prepareJoinedHeadingEdit,
	prepareSingleHeadingHistory,
	reuniteMarkedBoundary,
	splitMarkedBlock,
} from '../../../../e2e/fixtures/word-processing/layout-marker-transactions';

const { doc, page, paragraph, heading, blockquote, pageEnd, inlineBreak } = markerSchema.nodes;
const bold = markerSchema.marks.bold.create();

function para(text = '', attrs?: Attrs): Node {
	return paragraph.createChecked(attrs, text ? markerSchema.text(text) : null);
}

function onPage(...blocks: Node[]): Node {
	return page.createChecked(null, blocks);
}

function createState(...pages: Node[]): EditorState {
	return EditorState.create({ doc: doc.createChecked(null, pages), plugins: [history()] });
}

function pageBlockPos(state: EditorState, pageIndex: number, blockIndex = 0): number {
	const pagePos = state.doc.resolve(0).posAtIndex(pageIndex);
	return state.doc.resolve(pagePos + 1).posAtIndex(blockIndex);
}

function caret(state: EditorState, pos: number): EditorState {
	return state.apply(state.tr.setSelection(TextSelection.create(state.doc, pos)));
}

function split(
	state: EditorState,
	pageIndex: number,
	blockIndex: number,
	offset: number,
	token: string,
): EditorState {
	const pos = pageBlockPos(state, pageIndex, blockIndex) + 1 + offset;
	const tr = splitMarkedBlock(state, pos, token);
	tr.doc.check();
	return state.apply(tr);
}

function run(state: EditorState, command: Command): EditorState {
	let result = state;
	const handled = command(state, (tr) => {
		tr.doc.check();
		result = state.apply(tr);
	});
	expect(handled).toBe(true);
	expect(result).not.toBe(state);
	return result;
}

function withFiller(repair = false): EditorState {
	const base = createState(onPage(para('abcd')));
	const state = repair
		? base.reconfigure({ plugins: [...base.plugins, layoutMarkerUndoRepair()] })
		: base;
	const end = pageBlockPos(state, 0, 1);
	const tr = insertLayoutFiller(state, end);
	const withFiller = state.apply(tr);
	return caret(withFiller, end + 1);
}

function authoredBlocks(state: EditorState): Node {
	const encoded = encodeMarkedContent(state.doc);
	return decodeMarkedContent(encoded).child(0);
}

function promote(state: EditorState, tr: Transaction): EditorState {
	expect(promoteEditedFiller(state, tr)).toBe(tr);
	tr.doc.check();
	return state.apply(tr);
}

function expectFiller(state: EditorState, expected: boolean): void {
	expect(state.selection.$head.parent.attrs.layoutFiller).toBe(expected);
}

describe('keyboard deletion in a marked paragraph', () => {
	for (const direction of [-1, 1] as const) {
		it(`deletes one grapheme across a page and mark boundary in direction ${direction}`, () => {
			const text = paragraph.createChecked(null, [
				markerSchema.text('Ae', [bold]),
				markerSchema.text('\u0301Z'),
			]);
			const explicit = pageEnd.create();
			const tail = para('Keep this.');
			const authored = createState(onPage(text, explicit, tail));
			const layout = split(authored, 0, 0, 2, 'accent');
			const backwards = direction < 0;
			const pos = backwards ? pageBlockPos(layout, 1) + 1 : pageBlockPos(layout, 0) + 3;
			const selection = TextSelection.create(layout.doc, pos);
			const deleted = prepareParagraphDeletion(authored.doc, layout.doc, selection, direction);
			const remaining = paragraph.createChecked(null, [
				markerSchema.text('A', [bold]),
				markerSchema.text('Z'),
			]);
			const expected = createState(onPage(remaining, explicit, tail));
			expect(deleted?.doc.eq(expected.doc)).toBe(true);
			expect(deleted?.selection.head).toBe(3);
			expect(deleted?.selection.empty).toBe(true);
		});
	}

	it('does not remove an explicit page break with a caret or selection', () => {
		const explicit = pageEnd.create();
		const before = para('Before');
		const after = para('After');
		const authored = createState(onPage(before, explicit, after));
		const layout = createState(onPage(before, explicit), onPage(after));
		const end = pageBlockPos(layout, 0) + 1 + before.content.size;
		const start = pageBlockPos(layout, 1) + 1;
		const forward = TextSelection.create(layout.doc, end);
		const backward = TextSelection.create(layout.doc, start);
		const range = TextSelection.create(layout.doc, start + 1, end - 1);
		expect(prepareParagraphDeletion(authored.doc, layout.doc, forward, 1)).toBeUndefined();
		expect(prepareParagraphDeletion(authored.doc, layout.doc, backward, -1)).toBeUndefined();
		expect(prepareParagraphDeletion(authored.doc, layout.doc, range, 1)).toBeUndefined();
	});
});

describe('marked heading replacement', () => {
	const title = (text: string, attrs?: Attrs) =>
		heading.createChecked(attrs, markerSchema.text(text));

	it('joins only the crossed pair without putting its page wrappers into text history', () => {
		const start = createState(
			onPage(title('ab', { layoutOut: 'first' })),
			onPage(title('cd', { layoutIn: 'first', layoutOut: 'second' })),
			onPage(title('ef', { layoutIn: 'second' })),
		);
		const from = pageBlockPos(start, 0) + 2;
		const to = pageBlockPos(start, 1) + 2;
		const selected = start.apply(start.tr.setSelection(TextSelection.create(start.doc, to, from)));
		const layout = prepareJoinedHeadingEdit(selected, 'X');
		expect(layout).toBeDefined();
		const joined = selected.apply(layout!);
		expect(joined.doc.child(0).lastChild?.attrs.layoutOut).toBe('second');
		expect(joined.doc.child(1).firstChild?.attrs.layoutIn).toBe('second');
		expect(joined.selection.anchor).toBeGreaterThan(joined.selection.head);
		expect(encodeMarkedContent(joined.doc)).toBe(encodeMarkedContent(start.doc));
		expect(undoDepth(joined)).toBe(0);

		const changed = joined.apply(joined.tr.insertText('X'));
		expect(authoredBlocks(changed).childCount).toBe(1);
		expect(authoredBlocks(changed).textContent).toBe('aXdef');
		expect(undoDepth(changed)).toBe(1);
		const undone = run(changed, undo);
		expect(encodeMarkedContent(undone.doc)).toBe(encodeMarkedContent(start.doc));
		expect(run(undone, redo).doc.eq(changed.doc)).toBe(true);
	});

	it('coalesces a heading for history replay without promoting filler or changing its text', () => {
		const filler = para('', { layoutFiller: true });
		const state = createState(
			onPage(title('ab', { layoutOut: 'first' }), filler),
			onPage(filler, title('cd', { layoutIn: 'first' })),
			onPage(filler),
		);
		const prepared = state.apply(prepareSingleHeadingHistory(state));
		expect(prepared.doc.childCount).toBe(1);
		expect(prepared.doc.firstChild?.childCount).toBe(1);
		expect(encodeMarkedContent(prepared.doc)).toBe(encodeMarkedContent(state.doc));
		expect(undoDepth(prepared)).toBe(0);
	});

	it('refuses to rearrange a history document containing another authored block', () => {
		const state = createState(onPage(title('A heading'), para()));
		expect(() => prepareSingleHeadingHistory(state)).toThrow(/one verified heading/);
	});

	it.each(['explicit break', 'unmatched pair', 'multiple boundaries', 'multiple lines'] as const)(
		'leaves %s alone rather than inferring a join',
		(kind) => {
			const left = title('ab', { layoutOut: 'pair' });
			const right = title('cd', { layoutIn: kind === 'unmatched pair' ? 'other' : 'pair' });
			const leftPage =
				kind === 'explicit break' ? onPage(left, pageEnd.createChecked()) : onPage(left);
			const start =
				kind === 'multiple boundaries'
					? createState(
							leftPage,
							onPage(title('ef', { layoutIn: 'pair', layoutOut: 'next' })),
							onPage(title('cd', { layoutIn: 'next' })),
						)
					: createState(leftPage, onPage(right));
			const from = pageBlockPos(start, 0) + 2;
			const to = pageBlockPos(start, start.doc.childCount - 1) + 2;
			const selected = start.apply(
				start.tr.setSelection(TextSelection.create(start.doc, from, to)),
			);
			const text = kind === 'multiple lines' ? 'X\nY' : 'X';
			expect(prepareJoinedHeadingEdit(selected, text)).toBeUndefined();
		},
	);
});

describe('marked reflow transactions', () => {
	it('maps a reversed selection through a heading chain and preserves neighboring headings and inline marks', () => {
		const title = heading.createChecked({ level: 2 }, markerSchema.text('abcdefghijkl', [bold]));
		const separate = heading.createChecked({ level: 2 }, markerSchema.text('Separate'));
		const start = createState(
			onPage(title, separate, pageEnd.createChecked()),
			onPage(para('Next')),
		);
		const encoded = encodeMarkedContent(start.doc);
		const from = pageBlockPos(start, 0) + 2;
		const to = from + 10;
		const selection = TextSelection.create(start.doc, to, from);
		let state = start.apply(start.tr.setSelection(selection));
		state = split(state, 0, 0, 3, 'first');
		state = split(state, 1, 0, 6, 'last');
		state = split(state, 1, 0, 3, 'middle');
		const tokens = ['first', 'middle', 'last'];
		for (const [i, token] of tokens.entries()) {
			expect(state.doc.child(i).lastChild?.attrs.layoutOut).toBe(token);
			expect(state.doc.child(i + 1).firstChild?.attrs.layoutIn).toBe(token);
		}
		expect(encodeMarkedContent(state.doc)).toBe(encoded);
		expect(state.selection.$anchor.parent.textContent).toBe('jkl');
		expect(state.selection.$head.parent.textContent).toBe('abc');

		state = state.apply(reuniteMarkedBoundary(state, 2));
		expect(state.doc.childCount).toBe(4);
		expect(state.doc.child(1).firstChild?.attrs).toMatchObject({
			layoutIn: 'first',
			layoutOut: 'last',
		});
		state = state.apply(reuniteMarkedBoundary(state, 1));
		expect(state.doc.childCount).toBe(3);
		state = state.apply(reuniteMarkedBoundary(state, 1));
		state.doc.check();
		expect(state.doc.childCount).toBe(3);
		expect(state.doc.child(0).firstChild?.eq(title)).toBe(true);
		expect(state.doc.child(1).firstChild?.eq(separate)).toBe(true);
		expect(state.doc.child(1).child(1).type).toBe(pageEnd);
		expect(encodeMarkedContent(state.doc)).toBe(encoded);
		expect(state.selection.anchor).toBe(to);
		expect(state.selection.head).toBe(from);
		expect(undoDepth(state)).toBe(0);
		expect(undo(state)).toBe(false);
	});

	it('leaves a temporary filler after reuniting a sole tail, but keeps an authored blank', () => {
		const start = createState(onPage(para(), para('abcd', { align: 'center', indent: 3 })));
		let state = split(start, 0, 1, 2, 'pair');
		expect(state.doc.child(1).firstChild?.attrs).toMatchObject({
			peer: true,
			indent: 0,
			align: 'center',
		});
		state = caret(state, pageBlockPos(state, 1) + 2);
		state = state.apply(state.tr.setStoredMarks([bold]));
		state = state.apply(reuniteMarkedBoundary(state, 1));
		state.doc.check();
		expect(state.doc.child(1).firstChild?.eq(para('', { layoutFiller: true }))).toBe(true);
		expect(state.selection.$head.parent.textContent).toBe('abcd');
		expect(state.selection.$head.parentOffset).toBe(3);
		expect(state.storedMarks).toEqual([bold]);
		expect(encodeMarkedContent(state.doc)).toBe(encodeMarkedContent(start.doc));
		expect(authoredBlocks(state).childCount).toBe(2);
		expect(authoredBlocks(state).child(0).eq(para())).toBe(true);
		expect(undoDepth(state)).toBe(0);
	});

	it('refuses nested positions, malformed tokens, duplicate tokens and invalid reunion pairs', () => {
		const quote = blockquote.createChecked(null, para('nested'));
		const nested = createState(onPage(quote));
		expect(() => splitMarkedBlock(nested, 5, 'nested')).toThrow();
		expect(() => insertLayoutFiller(nested, 3)).toThrow();
		expect(enterMarkedBlock(caret(nested, 3))).toBe(false);
		const nestedMarker = blockquote.createChecked(null, para('nested', { layoutOut: 'nested' }));
		const invalidNested = createState(onPage(nestedMarker));
		expect(() => encodeMarkedContent(invalidNested.doc)).toThrow();

		const start = createState(onPage(para('abcdef')));
		expect(() => splitMarkedBlock(start, 4, '  ')).toThrow();
		const marked = split(start, 0, 0, 3, 'pair');
		expect(() => splitMarkedBlock(marked, 4, 'pair')).toThrow();
		expect(() => insertLayoutFiller(marked, pageBlockPos(marked, 1))).toThrow();
		const duplicate = createState(
			marked.doc.child(0),
			marked.doc.child(1),
			marked.doc.child(0),
			marked.doc.child(1),
		);
		expect(() => reuniteMarkedBoundary(duplicate, 1)).toThrow();
		const wrongTail = para('def', { layoutIn: 'other', peer: true, indent: 0 });
		const mismatched = createState(marked.doc.child(0), onPage(wrongTail));
		expect(() => reuniteMarkedBoundary(mismatched, 1)).toThrow();
		expect(() => encodeMarkedContent(mismatched.doc)).toThrow();
		const wrongLevel = createState(
			onPage(heading.createChecked({ level: 1, layoutOut: 'x' }, markerSchema.text('A'))),
			onPage(heading.createChecked({ level: 2, layoutIn: 'x' }, markerSchema.text('B'))),
		);
		expect(() => reuniteMarkedBoundary(wrongLevel, 1)).toThrow();
		const acrossBreak = createState(
			onPage(marked.doc.child(0).child(0), pageEnd.createChecked()),
			marked.doc.child(1),
		);
		expect(() => reuniteMarkedBoundary(acrossBreak, 1)).toThrow();
		expect(() => encodeMarkedContent(acrossBreak.doc)).toThrow();
	});
});

describe('marked authoring transactions', () => {
	it('promotes typing in one undo step across an intervening mapped layout split and reunion', () => {
		let state = withFiller();
		const before = encodeMarkedContent(state.doc);
		state = state.apply(state.tr.setStoredMarks([bold]));
		state = promote(state, state.tr.insertText('word'));
		const after = encodeMarkedContent(state.doc);
		expectFiller(state, false);
		expect(state.selection.$head.parent.firstChild?.marks).toEqual([bold]);
		expect(undoDepth(state)).toBe(1);

		state = split(state, 0, 0, 2, 'layout');
		expect(state.selection.$head.parent.textContent).toBe('word');
		expect(encodeMarkedContent(state.doc)).toBe(after);
		state = run(state, undo);
		expectFiller(state, true);
		expect(encodeMarkedContent(state.doc)).toBe(before);
		expect(undo(state)).toBe(false);
		state = state.apply(reuniteMarkedBoundary(state, 1));
		state = run(state, redo);
		expectFiller(state, false);
		expect(encodeMarkedContent(state.doc)).toBe(after);

		const end = state.selection.head;
		state = state.apply(closeHistory(state.tr.delete(end - 4, end)));
		expectFiller(state, false);
		expect(authoredBlocks(state).child(1).eq(para())).toBe(true);
		state = run(state, undo);
		expect(encodeMarkedContent(state.doc)).toBe(after);
	});

	it('refuses a snapshot when undo after splitting the promoted block leaves a stale endpoint', () => {
		let state = withFiller();
		state = promote(state, state.tr.insertText('word'));
		const edited = encodeMarkedContent(state.doc);
		state = split(state, 0, 1, 2, 'split-promoted-filler');
		expect(encodeMarkedContent(state.doc)).toBe(edited);
		state = run(state, undo);
		expect(state.doc.textContent).toBe('abcd');
		expect(state.doc.firstChild?.lastChild?.attrs).toMatchObject({
			layoutFiller: true,
			layoutOut: 'split-promoted-filler',
		});
		expect(undoDepth(state)).toBe(0);
		expect(() => encodeMarkedContent(state.doc)).toThrow('Marked layout filler has changed');
	});

	it.each([1, 2, 3])(
		'repairs a verified chain of %i boundaries and records one Redo event',
		(count) => {
			let state = withFiller(true);
			state = state.apply(state.tr.insertText('X', 2));
			const baseline = encodeMarkedContent(state.doc);
			state = promote(state, closeHistory(state.tr.insertText('abcdefgh')));
			for (let index = 0; index < count; index++) {
				state = split(state, index, index === 0 ? 1 : 0, 2, `boundary-${index}`);
			}
			const splitDoc = state.doc;
			const edited = encodeMarkedContent(splitDoc);
			const restoredSelection = state.selection;
			expect(undoDepth(state)).toBe(2);

			for (let cycle = 0; cycle < 2; cycle++) {
				state = run(state, undo);
				expect(encodeMarkedContent(state.doc)).toBe(baseline);
				expect(state.doc.firstChild?.lastChild?.eq(para('', { layoutFiller: true }))).toBe(true);
				expectFiller(state, true);
				expect(undoDepth(state)).toBe(1);
				expect(redoDepth(state)).toBe(1);

				state = run(state, redo);
				expect(state.doc.eq(splitDoc)).toBe(true);
				expect(encodeMarkedContent(state.doc)).toBe(edited);
				expect(state.selection.eq(restoredSelection)).toBe(true);
				expect(undoDepth(state)).toBe(2);
				expect(redoDepth(state)).toBe(0);
			}
			state = run(state, undo);
			state = run(state, undo);
			expect(authoredBlocks(state).textContent).toBe('abcd');
			expect(undoDepth(state)).toBe(0);
		},
	);

	it('does not repair when the original right endpoint did not match', () => {
		let state = withFiller(true);
		state = promote(state, state.tr.insertText('word'));
		state = split(state, 0, 1, 2, 'left-token');
		const right = pageBlockPos(state, 1);
		const invalidate = state.tr.setNodeAttribute(right, 'layoutIn', 'unrelated-token');
		state = state.apply(invalidate.setMeta('addToHistory', false));
		state = run(state, undo);
		expect(state.doc.firstChild?.lastChild?.attrs.layoutOut).toBe('left-token');
		expect(() => encodeMarkedContent(state.doc)).toThrow('Marked layout filler has changed');
	});

	it('refuses to repair a chain when a later boundary was already mismatched', () => {
		let state = withFiller(true);
		state = promote(state, state.tr.insertText('lengthy'));
		state = split(state, 0, 1, 2, 'first');
		state = split(state, 1, 0, 2, 'second');
		const tail = pageBlockPos(state, 2);
		const invalidate = state.tr.setNodeAttribute(tail, 'layoutIn', 'unrelated-token');
		state = state.apply(invalidate.setMeta('addToHistory', false));
		state = run(state, undo);
		expect(state.doc.textContent).toBe('abcd');
		expect(state.doc.firstChild?.lastChild?.attrs.layoutOut).toBe('first');
		expect(() => encodeMarkedContent(state.doc)).toThrow('Marked layout filler has changed');
	});

	it('detects an orphaned boundary after an ordinary cross-page replacement and its Redo', () => {
		const initial = createState(onPage(para('abcdef')));
		const configured = initial.reconfigure({
			plugins: [...initial.plugins, layoutMarkerUndoRepair()],
		});
		let state = split(configured, 0, 0, 3, 'replaced-boundary');
		const original = encodeMarkedContent(state.doc);
		const from = pageBlockPos(state, 0) + 1 + 2;
		const to = pageBlockPos(state, 1) + 1 + 1;
		const range = TextSelection.create(state.doc, from, to);
		state = state.apply(state.tr.setSelection(range));
		state = state.apply(state.tr.insertText('X'));
		expect(state.doc.textContent).toBe('abXef');
		expect(state.doc.firstChild?.firstChild?.attrs.layoutOut).toBe('replaced-boundary');
		expect(() => encodeMarkedContent(state.doc)).toThrow('Outgoing layout token has no match');
		state = run(state, undo);
		expect(encodeMarkedContent(state.doc)).toBe(original);
		state = run(state, redo);
		expect(state.doc.textContent).toBe('abXef');
		expect(() => encodeMarkedContent(state.doc)).toThrow('Outgoing layout token has no match');
	});

	it('does not clear a stale marker during an ordinary non-history transaction', () => {
		let state = withFiller(true);
		state = promote(state, state.tr.insertText('word'));
		state = split(state, 0, 1, 2, 'split-promoted-filler');
		const left = pageBlockPos(state, 0, 1);
		const right = pageBlockPos(state, 1);
		const tail = state.doc.child(1).child(0);
		const replace = state.tr.setNodeAttribute(left, 'layoutFiller', true);
		replace.delete(left + 1, right + tail.nodeSize - 1);
		state = state.apply(replace);
		expect(state.doc.firstChild?.lastChild?.attrs.layoutOut).toBe('split-promoted-filler');
		expect(() => encodeMarkedContent(state.doc)).toThrow('Marked layout filler has changed');
	});

	it.each(['inline insertion', 'attribute step', 'block markup'] as const)(
		'undoes and redoes promotion by %s',
		(kind) => {
			const start = withFiller();
			const before = encodeMarkedContent(start.doc);
			const pos = start.selection.head - 1;
			const tr = start.tr;
			if (kind === 'inline insertion') {
				tr.replaceSelectionWith(inlineBreak.createChecked());
			} else if (kind === 'attribute step') {
				tr.setNodeAttribute(pos, 'align', 'center');
			} else {
				tr.setNodeMarkup(pos, undefined, {
					...start.selection.$head.parent.attrs,
					align: 'center',
				});
			}
			let state = promote(start, tr);
			const after = encodeMarkedContent(state.doc);
			expect(state.doc.child(0).child(1).attrs.layoutFiller).toBe(false);
			expect(after).not.toBe(before);
			state = run(state, undo);
			expectFiller(state, true);
			expect(encodeMarkedContent(state.doc)).toBe(before);
			state = run(state, redo);
			expect(encodeMarkedContent(state.doc)).toBe(after);
		},
	);

	it('does not promote from a selection, stored marks, a no-op, paste or a range edit', () => {
		const state = withFiller();
		const pos = state.selection.head;
		const baseline = encodeMarkedContent(state.doc);
		const selectionOnly = state.tr.setSelection(TextSelection.create(state.doc, 2));
		const storedOnly = state.tr.setStoredMarks([bold]);
		const noChange = state.tr.setNodeAttribute(pos - 1, 'indent', paragraph.create().attrs.indent);
		for (const tr of [selectionOnly, storedOnly, noChange]) {
			const steps = tr.steps.length;
			expect(promoteEditedFiller(state, tr).steps).toHaveLength(steps);
			expect(encodeMarkedContent(tr.doc)).toBe(baseline);
		}
		const paste = state.tr.insertText('paste').setMeta('paste', true);
		expect(promoteEditedFiller(state, paste).doc.child(0).lastChild?.attrs.layoutFiller).toBe(true);
		expect(() => encodeMarkedContent(paste.doc)).toThrow();
		const range = TextSelection.create(state.doc, 2, pos);
		const ranged = state.apply(state.tr.setSelection(range));
		const edit = ranged.tr.insertText('not the selected filler alone', pos, pos);
		expect(promoteEditedFiller(ranged, edit).doc.child(0).lastChild?.attrs.layoutFiller).toBe(true);
		expect(() => encodeMarkedContent(edit.doc)).toThrow();
	});

	it('keeps text edited in a continuation in the logical paragraph through reunion and undo', () => {
		const start = createState(onPage(para('abcd', { indent: 3 })));
		let state = split(start, 0, 0, 2, 'continuation');
		state = caret(state, pageBlockPos(state, 1) + 2);
		state = promote(state, state.tr.insertText('X'));
		const after = encodeMarkedContent(state.doc);
		expect(
			authoredBlocks(state)
				.child(0)
				.eq(para('abcXd', { indent: 3 })),
		).toBe(true);
		state = state.apply(reuniteMarkedBoundary(state, 1));
		expect(encodeMarkedContent(state.doc)).toBe(after);
		state = run(state, undo);
		expect(encodeMarkedContent(state.doc)).toBe(encodeMarkedContent(start.doc));
		state = run(state, redo);
		expect(encodeMarkedContent(state.doc)).toBe(after);
	});

	it('Enter promotes exactly one authored blank without inserting a new block', () => {
		let state = withFiller();
		const before = encodeMarkedContent(state.doc);
		const childCount = state.doc.child(0).childCount;
		state = run(state, enterMarkedBlock);
		expectFiller(state, false);
		expect(state.doc.child(0).childCount).toBe(childCount);
		expect(authoredBlocks(state).child(1).eq(para())).toBe(true);
		state = run(state, undo);
		expectFiller(state, true);
		expect(encodeMarkedContent(state.doc)).toBe(before);
		state = run(state, redo);
		expectFiller(state, false);
	});

	it('Enter detaches only the selected paragraph boundary and maps undo/redo through reflow', () => {
		let state = createState(onPage(para('prefix'), para('abcdefgh', { indent: 3 })));
		const before = encodeMarkedContent(state.doc);
		state = split(state, 0, 1, 2, 'incoming');
		state = split(state, 1, 0, 2, 'detach');
		state = split(state, 2, 0, 2, 'outgoing');
		state = caret(state, pageBlockPos(state, 2) + 1);
		state = run(state, enterMarkedBlock);
		expect(state.doc.child(1).firstChild?.attrs).toMatchObject({
			layoutIn: 'incoming',
			layoutOut: null,
		});
		expect(state.doc.child(2).firstChild?.attrs).toMatchObject({
			layoutIn: null,
			layoutOut: 'outgoing',
			peer: false,
			indent: paragraph.create().attrs.indent,
		});
		const after = encodeMarkedContent(state.doc);
		expect(
			authoredBlocks(state)
				.child(1)
				.eq(para('abcd', { indent: 3 })),
		).toBe(true);
		expect(authoredBlocks(state).child(2).eq(para('efgh'))).toBe(true);
		state = split(state, 0, 0, 3, 'prefix-reflow');
		state = run(state, undo);
		expect(encodeMarkedContent(state.doc)).toBe(before);
		expect(undo(state)).toBe(false);
		state = run(state, redo);
		expect(encodeMarkedContent(state.doc)).toBe(after);

		const head = heading.createChecked(null, markerSchema.text('Title'));
		const title = split(createState(onPage(head)), 0, 0, 2, 'title');
		const titleContinuation = caret(title, pageBlockPos(title, 1) + 1);
		expect(enterMarkedBlock(titleContinuation)).toBe(false);
	});
});
