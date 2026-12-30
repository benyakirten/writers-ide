import { describe, expect, it } from 'vitest';
import type { Node } from 'prosemirror-model';
import { EditorState, TextSelection, type Transaction } from 'prosemirror-state';
import { history, redo, undo } from 'prosemirror-history';
import { decodeChapter } from './document';
import {
	appendPagedChapter,
	chapterPaginationProvenance,
	copyPagedSelection,
	createPagedManuscriptReader,
	mergeAtPagedChapterBoundary,
	paginateChapterFrom,
	pagedChapterSchema,
	pagedChapterDestination,
	preparePagedChapterCut,
	prependPagedChapter,
	readPagedChapter,
	readPagedChapterWindow,
	repairConsumedContinuation,
	splitPagedContinuation,
} from './paged-chapter-model';

const { doc, page, paragraph, heading, pageEnd } = pagedChapterSchema.nodes;
const { bold, italic } = pagedChapterSchema.marks;

function model(...pages: Node[][]): Node {
	const wrapped = pages.map((blocks) => page.createChecked(null, blocks));
	return doc.createChecked(null, wrapped);
}

function text(value: string) {
	return pagedChapterSchema.text(value);
}

describe('paged chapter projection', () => {
	it('keeps only authored blocks, joining marked heading and paragraph fragments', () => {
		const hooks = chapterPaginationProvenance();
		const filler = hooks.createFiller(paragraph);
		const boldHead = pagedChapterSchema.text('Head', [bold.create()]);
		const tail = pagedChapterSchema.text('ing', [italic.create()]);
		const paged = model(
			[heading.create({ level: 2, layoutOut: 'a' }, boldHead)],
			[
				filler,
				heading.create({ level: 2, layoutIn: 'a' }, tail),
				paragraph.create(),
				paragraph.create({ layoutOut: 'b' }, text('Long ')),
			],
			[
				paragraph.create({ layoutIn: 'b', indent: 0, peer: true }, text('paragraph')),
				pageEnd.create(),
			],
			[paragraph.create(null, text('After'))],
		);
		const authored = readPagedChapter(paged);
		expect(authored.toJSON()).toEqual({
			type: 'doc',
			content: [
				{
					type: 'heading',
					attrs: { level: 2 },
					content: [
						{ type: 'text', text: 'Head', marks: [{ type: 'bold' }] },
						{ type: 'text', text: 'ing', marks: [{ type: 'italic' }] },
					],
				},
				{ type: 'paragraph' },
				{ type: 'paragraph', content: [{ type: 'text', text: 'Long paragraph' }] },
				{ type: 'pageEnd' },
				{ type: 'paragraph', content: [{ type: 'text', text: 'After' }] },
			],
		});
		expect(
			readPagedChapter(paginateChapterFrom(decodeChapter(JSON.stringify(authored.toJSON())))).eq(
				authored,
			),
		).toBe(true);
	});

	it('cuts across a split endpoint and removes only the consumed outgoing marker', () => {
		const first = paragraph.create(
			{ layoutOut: 'same' },
			pagedChapterSchema.text('abc', [bold.create()]),
		);
		const continuation = paragraph.create({ layoutIn: 'same', indent: 0, peer: true }, text('def'));
		const next = paragraph.create(null, pagedChapterSchema.text('ghi', [italic.create()]));
		const paged = doc.createChecked(null, [
			page.createChecked(null, first),
			page.createChecked(null, continuation),
			page.createChecked({ chapterStart: 'second' }, next),
		]);
		const lastPage = paged.child(0).nodeSize + paged.child(1).nodeSize;
		const selection = TextSelection.create(paged, lastPage + 4, 3);
		const slice = copyPagedSelection(selection);
		expect(slice?.openStart).toBe(1);
		expect(slice?.openEnd).toBe(1);
		expect(slice?.content.textBetween(0, slice.content.size, '\n\n')).toBe('bcdef\n\ngh');
		const [firstBlock, secondBlock] = slice!.content.content;
		expect(firstBlock.attrs.layoutOut).toBeNull();
		expect(firstBlock.firstChild?.marks.map(({ type }) => type.name)).toEqual(['bold']);
		expect(secondBlock.firstChild?.marks.map(({ type }) => type.name)).toEqual(['italic']);
		const state = EditorState.create({ doc: paged, selection });
		const before = readPagedChapterWindow(paged, 'second');
		const cut = preparePagedChapterCut(state.tr, 'second', before);
		expect(cut?.slice.eq(slice!)).toBe(true);
		expect(cut?.transaction.doc.firstChild?.firstChild?.attrs.layoutOut).toBeNull();
		expect(cut?.expected.toJSON()).toEqual({
			type: 'doc',
			content: [
				{
					type: 'paragraph',
					content: [
						{ type: 'text', text: 'a', marks: [{ type: 'bold' }] },
						{ type: 'text', text: 'i', marks: [{ type: 'italic' }] },
					],
				},
			],
		});
	});

	it.each(['inside the head', 'at the continuation start'] as const)(
		'splits an authored paragraph %s without losing marks or adding a page break',
		(where) => {
			const boldText = pagedChapterSchema.text('abc', [bold.create()]);
			const italicText = pagedChapterSchema.text('def', [italic.create()]);
			const head = paragraph.create({ layoutOut: 'split' }, boldText);
			const peer = paragraph.create({ layoutIn: 'split', peer: true, indent: 0 }, italicText);
			const paged = model([head], [peer]);
			const continuation = where === 'at the continuation start';
			const position = continuation ? paged.child(0).nodeSize + 2 : 3;
			const selection = TextSelection.create(paged, position);
			const before = EditorState.create({ doc: paged, selection, plugins: [history()] });
			const enter = splitPagedContinuation(before.tr);
			expect(enter).toBeDefined();
			const split = before.apply(enter!);
			const authored = readPagedChapter(split.doc);
			const left = { type: 'text', text: continuation ? 'abc' : 'a', marks: [{ type: 'bold' }] };
			const right = { type: 'text', text: 'def', marks: [{ type: 'italic' }] };
			const tail = continuation ? [right] : [{ ...left, text: 'bc' }, right];
			expect(authored.toJSON()).toEqual({
				type: 'doc',
				content: [
					{ type: 'paragraph', content: [left] },
					{ type: 'paragraph', content: tail },
				],
			});
			let current = split;
			const dispatch = (transaction: Transaction) => {
				current = current.apply(transaction);
			};
			expect(undo(current, dispatch)).toBe(true);
			expect(current.doc.eq(before.doc)).toBe(true);
			expect(redo(current, dispatch)).toBe(true);
			expect(current.doc.eq(split.doc)).toBe(true);
		},
	);

	it('refuses unmatched continuations and does not guess across pages', () => {
		const left = paragraph.create({ layoutOut: 'a' }, text('One'));
		const right = paragraph.create({ layoutIn: 'b', peer: true, indent: 0 }, text('Two'));
		expect(() => readPagedChapter(model([left], [right]))).toThrow('Unmatched');
		const independent = model(
			[paragraph.create(null, text('One'))],
			[paragraph.create(null, text('Two'))],
		);
		expect(readPagedChapter(independent).childCount).toBe(2);
	});

	it('adds a page boundary without adding a break to either authored chapter', () => {
		const firstBody = decodeChapter(
			'{"type":"doc","content":[{"type":"paragraph"},{"type":"pageEnd"}]}',
		);
		const nextBody = decodeChapter('{"type":"doc","content":[{"type":"paragraph"}]}');
		const state = EditorState.create({ doc: paginateChapterFrom(firstBody) });
		const append = appendPagedChapter(state.tr, 'second', nextBody);
		expect(append.getMeta('addToHistory')).toBe(false);
		expect(append.doc.childCount).toBe(2);
		expect(append.doc.child(1).attrs.chapterStart).toBe('second');
		const projection = readPagedChapterWindow(append.doc, 'second');
		expect(projection.first.eq(firstBody)).toBe(true);
		expect(projection.next?.eq(nextBody)).toBe(true);
		const removedBoundary = append.setNodeAttribute(
			append.doc.child(0).nodeSize,
			'chapterStart',
			null,
		);
		expect(() => readPagedChapterWindow(removedBoundary.doc, 'second')).toThrow(
			'Missing chapter boundary',
		);
	});

	it('prepends a marked chapter without moving the caret to a different body', () => {
		const earlier = readPagedChapter(model([paragraph.create(null, text('Earlier'))]));
		const opening = readPagedChapter(model([paragraph.create(null, text('Opening'))]));
		const paged = paginateChapterFrom(opening, 'opening');
		const selection = TextSelection.create(paged, 4);
		const state = EditorState.create({ doc: paged, selection });
		const prepend = prependPagedChapter(state.tr, 'earlier', earlier);
		expect(prepend.getMeta('addToHistory')).toBe(false);
		expect(prepend.selection.$from.parent.textContent).toBe('Opening');
		expect(prepend.selection.$from.parentOffset).toBe(2);
		const read = createPagedManuscriptReader();
		const bodies = read(prepend.doc, ['earlier', 'opening']);
		expect(bodies.get('earlier')?.eq(earlier)).toBe(true);
		expect(bodies.get('opening')?.eq(opening)).toBe(true);
		expect(() => read(prepend.doc, ['opening', 'earlier'])).toThrow('Unexpected chapter boundary');
	});

	it('finds chapter text after a leading break without borrowing text from a later chapter', () => {
		const paged = doc.createChecked(null, [
			page.createChecked(null, paragraph.create(null, text('First'))),
			page.createChecked({ chapterStart: 'second' }, pageEnd.create()),
			page.createChecked(null, heading.create({ level: 2 }, text('Second heading'))),
			page.createChecked({ chapterStart: 'third' }, pageEnd.create()),
			page.createChecked({ chapterStart: 'fourth' }, paragraph.create(null, text('Fourth'))),
		]);
		const secondPage = paged.child(0).nodeSize;
		const secondText = secondPage + paged.child(1).nodeSize + 2;
		const thirdPage = secondText - 2 + paged.child(2).nodeSize;
		expect(pagedChapterDestination(paged, 'first', 'first')).toEqual({ page: 0, text: 2 });
		expect(pagedChapterDestination(paged, 'first', 'second')).toEqual({
			page: secondPage,
			text: secondText,
		});
		expect(pagedChapterDestination(paged, 'first', 'third')).toEqual({ page: thirdPage });
		expect(pagedChapterDestination(paged, 'first', 'unloaded')).toBeUndefined();
	});

	it('keeps later projections when an earlier chapter changes and rejects unordered markers', () => {
		const first = readPagedChapter(model([paragraph.create(null, text('First'))]));
		const second = readPagedChapter(model([paragraph.create(null, text('Second'))]));
		const third = readPagedChapter(model([paragraph.create(null, text('Third'))]));
		const state = EditorState.create({ doc: paginateChapterFrom(first) });
		const withSecond = appendPagedChapter(state.tr, 'second', second);
		const appended = appendPagedChapter(withSecond, 'third', third);
		const read = createPagedManuscriptReader();
		const ids = ['first', 'second', 'third'];
		const before = read(appended.doc, ids);
		const edited = appended.insertText('Edited ', 2);
		const after = read(edited.doc, ids);
		expect([...after.keys()]).toEqual(ids);
		expect(after.get('first')?.textContent).toBe('Edited First');
		expect(after.get('second')).toBe(before.get('second'));
		expect(after.get('third')).toBe(before.get('third'));
		expect(() => read(edited.doc, ['first', 'third', 'second'])).toThrow(
			'Unexpected chapter boundary',
		);
	});

	it('joins only the known adjacent chapter at a collapsed boundary', () => {
		const first = paragraph.create(null, text('First'));
		const second = paragraph.create(null, text('Second'));
		const pages = [
			page.createChecked(null, first),
			page.createChecked({ chapterStart: 'second' }, second),
		];
		const paged = doc.createChecked(null, pages);
		const end = 2 + first.content.size;
		const atEnd = EditorState.create({ doc: paged, selection: TextSelection.create(paged, end) });
		expect(mergeAtPagedChapterBoundary(atEnd.tr, 'unread', 'forward')).toBeUndefined();
		expect(
			mergeAtPagedChapterBoundary(
				atEnd.tr.setSelection(TextSelection.create(paged, 2, end)),
				'second',
				'forward',
			),
		).toBeUndefined();
		const merge = mergeAtPagedChapterBoundary(atEnd.tr, 'second', 'forward');
		expect(merge?.doc.childCount).toBe(1);
		expect(
			readPagedChapter(merge!.doc).textBetween(0, first.nodeSize + second.nodeSize, '\n'),
		).toBe('First\nSecond');
	});

	it('repairs a consumed history continuation, but not an ordinary deletion', () => {
		const body = decodeChapter(
			'{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"original"}]}]}',
		);
		const initial = EditorState.create({ doc: paginateChapterFrom(body), plugins: [history()] });
		const edited = initial.apply(initial.tr.insertText('added text ', 2));
		const splitAt = 7;
		const layout = edited.tr.split(splitAt, 2).setMeta('addToHistory', false);
		const nextPosition = layout.doc.child(0).nodeSize + 1;
		chapterPaginationProvenance().recordSplit(layout, 1, nextPosition);
		const paged = edited.apply(layout);
		const inverse: Transaction[] = [];
		undo(paged, (transaction) => inverse.push(transaction));
		const [undone] = inverse;
		expect(() => readPagedChapter(undone.doc)).toThrow('Missing page continuation');
		const repair = repairConsumedContinuation(undone);
		expect(repair).toBeDefined();
		const fixed = repair?.apply(undone.doc).doc;
		expect(fixed && readPagedChapter(fixed).eq(body)).toBe(true);
		const ordinary = paged.tr;
		for (const step of undone.steps) {
			ordinary.step(step);
		}
		expect(repairConsumedContinuation(ordinary)).toBeUndefined();
	});

	it('refuses unrepresentable formatting instead of stripping it', () => {
		const aligned = paragraph.create({ align: 'center' }, text('Centered'));
		const changedFiller = paragraph.create({ layoutFiller: true }, text('Typed into filler'));
		for (const block of [aligned, changedFiller]) {
			expect(() => readPagedChapter(model([block]))).toThrow('not supported');
		}
	});
});
