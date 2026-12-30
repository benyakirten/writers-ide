import { Fragment, type Node, Slice } from 'prosemirror-model';
import { describe, expect, it } from 'vitest';
import {
	AuthoredProjectHistory,
	projectSelectionToLayout,
} from '../../../../e2e/fixtures/word-processing/authored-project-history';
import { markerSchema } from '../../../../e2e/fixtures/word-processing/layout-marker-model';

const { doc, page, paragraph, heading, pageEnd, image, inlineBreak } = markerSchema.nodes;
const { bold, italic, link } = markerSchema.marks;
const note = { id: 'research-1', text: 'Check the map.' };
const filler = paragraph.createChecked({ layoutFiller: true });
const targetIndex = 3;

function onPage(...blocks: Node[]): Node {
	return page.createChecked({ index: 0 }, blocks);
}

function chapter(): Node {
	const inline = Fragment.fromArray([
		markerSchema.text('ab', [bold.create()]),
		image.createChecked({ src: 'map.png', alt: 'Map' }),
		inlineBreak.createChecked(),
		markerSchema.text('cdefghij', [italic.create()]),
	]);
	return doc.createChecked(
		null,
		onPage(
			heading.createChecked(null, markerSchema.text('Title')),
			paragraph.createChecked(),
			pageEnd.createChecked(),
			paragraph.createChecked({ indent: 3 }, inline),
			paragraph.createChecked(null, markerSchema.text('After')),
		),
	);
}

function splitLayout(authored: Node, ...cuts: number[]): Node {
	const source = authored.child(0);
	const target = source.child(targetIndex);
	const pages = [onPage(source.child(0), source.child(1), source.child(2)), onPage(filler)];
	const ends = [...cuts, target.content.size];
	let start = 0;
	for (const [index, end] of ends.entries()) {
		const incoming = index === 0 ? null : `split-${index}`;
		const outgoing = index === cuts.length ? null : `split-${index + 1}`;
		const attrs = {
			...target.attrs,
			indent: incoming === null ? target.attrs.indent : 0,
			peer: incoming !== null,
			layoutIn: incoming,
			layoutOut: outgoing,
		};
		const content = target.content.cut(start, end);
		const fragment = paragraph.createChecked(attrs, content);
		pages.push(
			outgoing === null ? onPage(fragment, source.child(targetIndex + 1)) : onPage(fragment),
		);
		start = end;
	}
	return doc.createChecked(null, pages);
}

function pos(input: Node, pageIndex: number, blockIndex: number, offset = 0): number {
	const pageStart = input.resolve(0).posAtIndex(pageIndex) + 1;
	const blockStart = input.resolve(pageStart).posAtIndex(blockIndex);
	return blockStart + 1 + offset;
}

function reverseRange(layout: Node) {
	return { anchor: pos(layout, 3, 0, 3), head: pos(layout, 2, 0, 4) };
}

function depths(history: AuthoredProjectHistory): number[] {
	return [history.undoDepth, history.redoDepth];
}

describe('authored project history', () => {
	it('undoes and redoes a reverse cross-page text replacement and its note as one entry', () => {
		const authored = chapter();
		const wide = splitLayout(authored, 6);
		const history = new AuthoredProjectHistory(authored);
		const range = reverseRange(wide);
		history.replaceAndAddNote(wide, range, 'NE', note);

		const edited = history.current;
		const editedBlock = edited.doc.child(0).child(targetIndex);
		const expectedContent = Fragment.fromArray([
			markerSchema.text('ab', [bold.create()]),
			image.createChecked({ src: 'map.png', alt: 'Map' }),
			inlineBreak.createChecked(),
			markerSchema.text('NE', [link.create({ href: '#research-1' }), italic.create()]),
			markerSchema.text('hij', [italic.create()]),
		]);
		expect(editedBlock.content.eq(expectedContent)).toBe(true);
		expect(editedBlock.attrs).toEqual(authored.child(0).child(targetIndex).attrs);
		expect(edited.notes).toEqual([note]);
		const cursor = pos(edited.doc, 0, targetIndex, 6);
		expect(edited.selection).toEqual({ anchor: cursor, head: cursor });
		expect(depths(history)).toEqual([1, 0]);

		expect(history.undo()).toBe(true);
		expect(history.current).toEqual({
			doc: authored,
			notes: [],
			selection: {
				anchor: pos(authored, 0, targetIndex, 9),
				head: pos(authored, 0, targetIndex, 4),
			},
		});
		expect(history.undo()).toBe(false);

		// A narrower layout introduces a new split before the inline objects and moves the old split.
		const narrow = splitLayout(authored, 2, 7);
		const narrowSnapshot = narrow.toJSON();
		const narrowRange = { anchor: pos(narrow, 4, 0, 2), head: pos(narrow, 3, 0, 2) };
		expect(projectSelectionToLayout(wide, authored, history.current.selection)).toEqual(range);
		expect(projectSelectionToLayout(narrow, authored, history.current.selection)).toEqual(
			narrowRange,
		);
		expect(depths(history)).toEqual([0, 1]);

		expect(history.redo()).toBe(true);
		expect(history.current).toBe(edited);
		const editedLayout = splitLayout(edited.doc, 2, 6);
		const layoutCursor = pos(editedLayout, 4, 0);
		expect(projectSelectionToLayout(editedLayout, edited.doc, edited.selection)).toEqual({
			anchor: layoutCursor,
			head: layoutCursor,
		});
		expect(narrow.toJSON()).toEqual(narrowSnapshot);
		expect(history.redo()).toBe(false);
		expect(depths(history)).toEqual([1, 0]);

		const secondHistory = new AuthoredProjectHistory(authored);
		secondHistory.replaceAndAddNote(narrow, narrowRange, 'NE', note);
		expect(secondHistory.current).toEqual(edited);
	});

	it.each(['X', 'NEW'])('undoes and redoes a text-only replacement with %s', (text) => {
		const authored = chapter();
		const layout = splitLayout(authored, 6);
		const range = reverseRange(layout);
		const history = new AuthoredProjectHistory(authored);
		history.addNote(note);
		const { notes } = history.current;
		history.replaceText(layout, range, text);

		const edited = history.current;
		const editedBlock = edited.doc.child(0).child(targetIndex);
		const expectedContent = Fragment.fromArray([
			markerSchema.text('ab', [bold.create()]),
			image.createChecked({ src: 'map.png', alt: 'Map' }),
			inlineBreak.createChecked(),
			markerSchema.text(`${text}hij`, [italic.create()]),
		]);
		expect(editedBlock.content.eq(expectedContent)).toBe(true);
		expect(edited.notes).toBe(notes);
		const cursor = pos(edited.doc, 0, targetIndex, 4 + text.length);
		expect(edited.selection).toEqual({ anchor: cursor, head: cursor });
		expect(depths(history)).toEqual([2, 0]);

		expect(history.undo()).toBe(true);
		expect(history.current.doc).toBe(authored);
		expect(history.current.notes).toBe(notes);
		expect(history.current.selection).toEqual({
			anchor: pos(authored, 0, targetIndex, 9),
			head: pos(authored, 0, targetIndex, 4),
		});
		expect(depths(history)).toEqual([1, 1]);

		expect(history.redo()).toBe(true);
		expect(history.current).toBe(edited);
		expect(depths(history)).toEqual([2, 0]);
	});

	it('refuses an adjacent-paragraph trial that would cross an authored page break', () => {
		const first = paragraph.createChecked(null, markerSchema.text('First paragraph'));
		const last = paragraph.createChecked(null, markerSchema.text('Last paragraph'));
		const explicit = pageEnd.createChecked();
		const authored = doc.createChecked(null, onPage(first, explicit, last));
		const layout = doc.createChecked(null, [onPage(first, explicit), onPage(last)]);
		const history = new AuthoredProjectHistory(authored);
		const range = { anchor: pos(layout, 1, 0, 2), head: pos(layout, 0, 0, 2) };
		expect(() => history.replaceAcrossAdjacentParagraphs(layout, range, 'x')).toThrow(
			'two adjacent logical paragraphs',
		);
		expect(history.current.doc).toBe(authored);
		expect(depths(history)).toEqual([0, 0]);
	});

	it('refuses clipboard layout markers without adding a project history point', () => {
		const first = paragraph.createChecked(null, markerSchema.text('First paragraph'));
		const last = paragraph.createChecked(null, markerSchema.text('Last paragraph'));
		const authored = doc.createChecked(null, onPage(first, last));
		const layout = doc.createChecked(null, [onPage(first), onPage(last)]);
		const history = new AuthoredProjectHistory(authored);
		const range = { anchor: pos(layout, 1, 0, 2), head: pos(layout, 0, 0, 2) };
		const marked = paragraph.createChecked(
			{ layoutOut: 'clipboard-split' },
			markerSchema.text('Pasted text'),
		);
		const slice = new Slice(Fragment.fromArray([marked, last]), 1, 1);
		expect(() => history.pasteAcrossAdjacentParagraphs(layout, range, slice)).toThrow(
			'without layout markers',
		);
		expect(history.current.doc).toBe(authored);
		expect(depths(history)).toEqual([0, 0]);
	});

	it('projects split endpoints into the range without reversing anchor and head', () => {
		const authored = chapter();
		const layout = splitLayout(authored, 4, 9);
		const from = pos(authored, 0, targetIndex, 4);
		const to = pos(authored, 0, targetIndex, 9);
		const start = pos(layout, 3, 0);
		const end = pos(layout, 3, 0, 5);
		expect(projectSelectionToLayout(layout, authored, { anchor: from, head: to })).toEqual({
			anchor: start,
			head: end,
		});
		expect(projectSelectionToLayout(layout, authored, { anchor: to, head: from })).toEqual({
			anchor: end,
			head: start,
		});
	});

	it('tracks a note-only action without a document edit or selection change', () => {
		const history = new AuthoredProjectHistory(chapter());
		const before = history.current;
		const input = { ...note };
		history.addNote(input);
		input.text = 'Changed by the caller';
		const after = history.current;
		expect(after.doc).toBe(before.doc);
		expect(after.selection).toEqual(before.selection);
		expect(after.notes).toEqual([note]);
		expect(Object.isFrozen(after)).toBe(true);
		expect(Object.isFrozen(after.notes)).toBe(true);
		expect(Object.isFrozen(after.notes[0])).toBe(true);
		expect(Object.isFrozen(after.selection)).toBe(true);
		expect(depths(history)).toEqual([1, 0]);
		expect(history.undo()).toBe(true);
		expect(history.current).toBe(before);
		expect(history.redo()).toBe(true);
		expect(history.current).toBe(after);
	});

	it('loads initial notes without history and tracks edits to an existing note', () => {
		const authored = chapter();
		const input = [{ ...note }];
		const history = new AuthoredProjectHistory(authored, input);
		const before = history.current;
		input[0].text = 'Changed by the caller';
		input.length = 0;
		expect(before.notes).toEqual([note]);
		expect(Object.isFrozen(before.notes)).toBe(true);
		expect(Object.isFrozen(before.notes[0])).toBe(true);
		expect(depths(history)).toEqual([0, 0]);
		expect(history.undo()).toBe(false);
		expect(history.editNote(note.id, note.text)).toBe(false);
		expect(() => history.editNote('missing', 'Invalid')).toThrow(/existing/);
		expect(() => new AuthoredProjectHistory(authored, [note, note])).toThrow(/Duplicate/);
		expect(history.current).toBe(before);

		expect(history.editNote(note.id, 'Read the map.')).toBe(true);
		const after = history.current;
		expect(after.doc).toBe(before.doc);
		expect(after.selection).toEqual(before.selection);
		expect(after.notes).toEqual([{ id: note.id, text: 'Read the map.' }]);
		expect(depths(history)).toEqual([1, 0]);
		expect(history.undo()).toBe(true);
		expect(history.current).toBe(before);
		expect(history.editNote(note.id, note.text)).toBe(false);
		expect(history.redo()).toBe(true);
		expect(history.current).toBe(after);
	});

	it('refuses invalid edits without changing the current snapshot or either stack', () => {
		const authored = chapter();
		const layout = splitLayout(authored, 6);
		const valid = reverseRange(layout);
		const history = new AuthoredProjectHistory(authored);
		history.addNote(note);
		history.addNote({ id: 'pending', text: 'Redo me.' });
		history.undo();
		const before = history.current;
		const fresh = { id: 'fresh', text: 'Do not add me.' };
		const invalidRanges = [
			{ anchor: 0, head: valid.head },
			{ anchor: valid.anchor + 0.5, head: valid.head },
			{ anchor: pos(layout, 1, 0), head: valid.head }, // Filler.
			{ anchor: pos(layout, 0, 0), head: valid.head }, // Heading.
			{ anchor: pos(layout, 0, 1), head: valid.anchor }, // Authored blank in another block.
			{ anchor: valid.head - 1, head: valid.head }, // Same page.
			{ anchor: pos(layout, 3, 0), head: pos(layout, 2, 0, 6) }, // Only layout wrappers.
		];
		for (const range of invalidRanges) {
			expect(() => history.replaceAndAddNote(layout, range, 'NE', fresh)).toThrow(RangeError);
			expect(() => history.replaceText(layout, range, 'NE')).toThrow(RangeError);
			expect(history.current).toBe(before);
			expect(depths(history)).toEqual([1, 1]);
		}
		expect(() => history.replaceAndAddNote(layout, valid, 'NE', note)).toThrow(/Duplicate/);
		expect(() => history.addNote({ id: '#not-simple', text: 'Invalid' })).toThrow(/simple/);
		expect(() => history.replaceAndAddNote(layout, valid, '', fresh)).toThrow(/nonempty/);
		expect(() => history.replaceText(layout, valid, '')).toThrow(/nonempty/);
		expect(history.current).toBe(before);
		expect(depths(history)).toEqual([1, 1]);
		expect(history.redo()).toBe(true);
		expect(history.current.notes.map(({ id }) => id)).toEqual([note.id, 'pending']);
	});

	it('validates bootstrap documents and refuses mismatched or orphaned layout content', () => {
		const authored = chapter();
		const layout = splitLayout(authored, 6);
		const range = reverseRange(layout);
		const head = layout.child(2).child(0);
		const orphan = doc.createChecked(null, [layout.child(0), layout.child(1), onPage(head)]);
		const withFiller = doc.createChecked(null, onPage(paragraph.createChecked(), filler));
		expect(() => new AuthoredProjectHistory(layout)).toThrow(/bootstrap/);
		expect(() => new AuthoredProjectHistory(withFiller)).toThrow(/filler/);

		const history = new AuthoredProjectHistory(authored);
		const before = history.current;
		expect(() => history.replaceAndAddNote(orphan, range, 'NE', note)).toThrow(/no match/);
		expect(() => projectSelectionToLayout(orphan, authored, before.selection)).toThrow(/no match/);
		history.replaceAndAddNote(layout, range, 'NE', note);
		const edited = history.current;
		const otherNote = { id: 'other', text: 'No stale layout edits' };
		expect(() => history.replaceAndAddNote(layout, range, 'other', otherNote)).toThrow(
			/does not match/,
		);
		expect(() => history.replaceText(layout, range, 'other')).toThrow(/does not match/);
		expect(() => projectSelectionToLayout(layout, edited.doc, edited.selection)).toThrow(
			/does not match/,
		);
		expect(history.current).toBe(edited);
		expect(depths(history)).toEqual([1, 0]);
	});
});
