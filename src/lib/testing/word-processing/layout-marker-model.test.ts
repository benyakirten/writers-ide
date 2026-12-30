import { Fragment, type Attrs, type Node } from 'prosemirror-model';
import { EditorState } from 'prosemirror-state';
import { describe, expect, it } from 'vitest';
import { schema } from '$lib/editor/prosemirror/view/schema';
import { PageLayoutManager } from '$lib/editor/state/pagination/page-layout.svelte';
import { createMarkedPageProvenance } from '../../../../e2e/fixtures/word-processing/marked-page-provenance';
import {
	decodeAuthoredContent,
	encodeAuthoredContent,
} from '../../../../e2e/fixtures/word-processing/authored-content-probe';
import {
	decodeMarkedContent,
	encodeMarkedContent,
	markerSchema,
} from '../../../../e2e/fixtures/word-processing/layout-marker-model';

const { doc, page, paragraph, heading, blockquote, pageEnd, image, inlineBreak } =
	markerSchema.nodes;
const end = pageEnd.createChecked();
const blank = paragraph.createChecked();
const filler = paragraph.createChecked({ layoutFiller: true });

function onPage(...blocks: Node[]): Node {
	return page.createChecked({ index: 40 }, blocks);
}

function markedDoc(...pages: Node[]): Node {
	return doc.createChecked(null, pages);
}

function prose(text: string, attrs?: Attrs): Node {
	return paragraph.createChecked(attrs, markerSchema.text(text));
}

function title(text: string, attrs: Attrs = {}): Node {
	return heading.createChecked({ level: 2, ...attrs }, markerSchema.text(text));
}

function head(token = 'a'): Node {
	return prose('Head ', { layoutOut: token });
}

function tail(token = 'a', attrs: Attrs = {}): Node {
	return prose('tail', { indent: 0, peer: true, layoutIn: token, ...attrs });
}

function baseline(doc: Node): string {
	return encodeAuthoredContent(schema.nodeFromJSON(doc.toJSON()));
}

function reuniteFirstPair(
	input: Node,
	manager = new PageLayoutManager(createMarkedPageProvenance().hooks),
): Node {
	const { tr } = EditorState.create({ doc: input });
	const left = input.child(0);
	manager.reunitePeeredParagraphs(
		tr,
		{ pageNode: left, pageOffset: 0, pageEl: document.createElement('div') },
		{ pageNode: input.child(1), pageOffset: left.nodeSize, pageEl: document.createElement('div') },
	);
	return tr.doc;
}

describe('layout marker model', () => {
	it('keeps production schema ordering and defaults with only trial markers added', () => {
		const expectedNodes = [...Object.keys(schema.nodes), 'chapterBoundary'];
		expect(Object.keys(markerSchema.nodes)).toEqual(expectedNodes);
		expect(Object.keys(markerSchema.marks)).toEqual(Object.keys(schema.marks));
		expect(paragraph.createAndFill()?.attrs).toEqual({
			...schema.nodes.paragraph.createAndFill()?.attrs,
			layoutIn: null,
			layoutOut: null,
			layoutFiller: false,
		});
		expect(heading.createAndFill()?.attrs).toEqual({
			...schema.nodes.heading.createAndFill()?.attrs,
			layoutIn: null,
			layoutOut: null,
		});
		const production = decodeAuthoredContent('[{"type":"paragraph"}]');
		expect(() => encodeMarkedContent(production)).toThrow(/markerSchema/);
	});

	it('reports decode phases without changing the decoded chapter', () => {
		const formatted = markerSchema.text('Inés', [markerSchema.marks.bold.create()]);
		const input = markedDoc(
			onPage(paragraph.createChecked(null, formatted), end, prose('After the break')),
		);
		const encoded = encodeMarkedContent(input);
		const timings: { phase: string; ms: number }[] = [];
		const observed = decodeMarkedContent(encoded, (phase, ms) => timings.push({ phase, ms }));
		const ordinary = decodeMarkedContent(encoded);
		expect(observed.eq(ordinary)).toBe(true);
		expect(encodeMarkedContent(observed)).toBe(encoded);
		expect(timings.map(({ phase }) => phase)).toEqual(['parse', 'authored', 'projection']);
		for (const { ms } of timings) {
			expect(Number.isFinite(ms) && ms >= 0).toBe(true);
		}
	});

	it('rejects foreign marks inside a markerSchema document', () => {
		const bold = schema.marks.bold.create();
		const text = markerSchema.text('Foreign mark', [bold]);
		const input = markedDoc(onPage(paragraph.createChecked(null, text)));
		expect(() => encodeMarkedContent(input)).toThrow(/mark from another schema/);
	});

	it('joins a chain and preserves head indentation, inline content, intact nested blocks and authored breaks', () => {
		const bold = markerSchema.marks.bold.create();
		const italic = markerSchema.marks.italic.create();
		const inline = Fragment.fromArray([
			markerSchema.text('marked text', [bold]),
			image.createChecked({ src: 'map.png', alt: 'Map' }),
			inlineBreak.createChecked(),
			markerSchema.text('next line', [italic]),
		]);
		const attrs = { align: 'center', indent: 3 };
		const peer = { align: 'center', peer: true, indent: 0 };
		const quote = blockquote.createChecked(null, [title('Nested title'), prose('Nested prose')]);
		const final = prose('After the break');
		const whole = paragraph.createChecked(attrs, inline);
		const unsplit = markedDoc(onPage(whole, quote, end, final));
		const split = markedDoc(
			onPage(paragraph.createChecked({ ...attrs, layoutOut: 'a' }, inline.cut(0, 3))),
			onPage(paragraph.createChecked({ ...peer, layoutIn: 'a', layoutOut: 'b' }, inline.cut(3, 7))),
			onPage(paragraph.createChecked({ ...peer, layoutIn: 'b' }, inline.cut(7)), quote, end),
			onPage(final),
		);

		const before = JSON.stringify(split.toJSON());
		const encoded = encodeMarkedContent(split);
		const reopened = decodeMarkedContent(encoded);
		expect(encoded).toBe(baseline(unsplit));
		expect(decodeAuthoredContent(encoded).firstChild?.child(2).type).toBe(schema.nodes.pageEnd);
		expect(reopened.type).toBe(doc);
		expect(reopened.childCount).toBe(1);
		expect(reopened.firstChild?.attrs.index).toBe(0);
		expect(reopened.firstChild?.firstChild?.eq(whole)).toBe(true);
		expect(encodeMarkedContent(reopened)).toBe(encoded);
		expect(JSON.stringify(split.toJSON())).toBe(before);
	});

	it('joins only paired headings and keeps same-level authored headings independent', () => {
		const separate = title('Separate');
		const alsoSeparate = title('Also separate');
		const split = markedDoc(
			onPage(separate, title('A ', { layoutOut: 'h1' })),
			onPage(title('split ', { layoutIn: 'h1', layoutOut: 'h2' })),
			onPage(title('heading', { layoutIn: 'h2' }), alsoSeparate),
			onPage(title('Still separate')),
		);
		const unsplit = markedDoc(
			onPage(separate, title('A split heading'), alsoSeparate, title('Still separate')),
		);
		expect(encodeMarkedContent(split)).toBe(baseline(unsplit));
	});

	it('keeps authored blanks and omits only untouched filler', () => {
		const input = markedDoc(onPage(blank, filler), onPage(filler));
		const encoded = encodeMarkedContent(input);
		expect(encoded).toBe(baseline(markedDoc(onPage(blank))));
		expect(decodeMarkedContent(encoded).firstChild?.firstChild?.eq(blank)).toBe(true);
	});

	it('accepts untouched filler at adjacent page edges but never skips an authored blank', () => {
		const split = markedDoc(onPage(blank, head(), filler), onPage(filler, tail()));
		const original = markedDoc(onPage(blank, prose('Head tail')));
		expect(encodeMarkedContent(split)).toBe(baseline(original));
		const withAuthoredBlank = markedDoc(onPage(head(), blank), onPage(tail()));
		expect(() => encodeMarkedContent(withAuthoredBlank)).toThrow(/no match/);
		const withLeadingBlank = markedDoc(onPage(head()), onPage(blank, tail()));
		expect(() => encodeMarkedContent(withLeadingBlank)).toThrow(/no match/);
	});

	it('reunites a matched pair through untouched edge fillers without moving the explicit break', () => {
		const input = markedDoc(
			onPage(blank, head(), filler, filler),
			onPage(filler, tail(), end),
			onPage(prose('After the break.')),
		);
		const reunited = reuniteFirstPair(input);
		expect(reunited.child(0).content.eq(onPage(blank, prose('Head tail')).content)).toBe(true);
		expect(reunited.child(1).content.eq(onPage(end).content)).toBe(true);
		expect(reunited.child(2)).toBe(input.child(2));
		expect(encodeMarkedContent(reunited)).toBe(encodeMarkedContent(input));
		expect(reuniteFirstPair(input, new PageLayoutManager())).toBe(input);
	});

	it('keeps a page valid when reunion consumes its only authored block', () => {
		const input = markedDoc(onPage(head(), filler), onPage(filler, tail()));
		const reunited = reuniteFirstPair(input);
		expect(reunited.child(0).content.eq(onPage(prose('Head tail')).content)).toBe(true);
		expect(reunited.child(1).content.eq(onPage(filler).content)).toBe(true);
		expect(encodeMarkedContent(reunited)).toBe(encodeMarkedContent(input));
	});

	it.each([
		['an authored blank', blank],
		['a changed filler', prose('Edited filler', { layoutFiller: true })],
		['an explicit break', end],
	] as const)('does not reunite through %s', (_label, barrier) => {
		const input = markedDoc(onPage(head(), barrier, filler), onPage(filler, tail()));
		expect(reuniteFirstPair(input)).toBe(input);
	});

	it('does not remove edge fillers when the split tokens disagree', () => {
		const input = markedDoc(onPage(head('a'), filler), onPage(filler, tail('b')));
		expect(reuniteFirstPair(input)).toBe(input);
	});

	it('rejects an all-filler snapshot instead of inventing an authored blank', () => {
		expect(() => encodeMarkedContent(markedDoc(onPage(filler)))).toThrow(/all-filler/);
	});

	it.each([
		['text', prose('written', { layoutFiller: true })],
		[
			'an inline object',
			paragraph.createChecked({ layoutFiller: true }, inlineBreak.createChecked()),
		],
		['changed alignment', paragraph.createChecked({ layoutFiller: true, align: 'center' })],
		['changed indentation', paragraph.createChecked({ layoutFiller: true, indent: 0 })],
		['a boundary marker', paragraph.createChecked({ layoutFiller: true, layoutOut: 'a' })],
	] as const)('rejects filler with %s', (_label, changed) => {
		expect(() => encodeMarkedContent(markedDoc(onPage(blank, changed)))).toThrow(
			/filler has changed/,
		);
	});

	it.each([
		['a lookalike neighbor with the wrong token', [onPage(head()), onPage(tail('b'))], /no match/],
		['a same-page pair', [onPage(head(), tail())], /no match/],

		['a duplicate token', [onPage(head()), onPage(tail(), head()), onPage(tail())], /Duplicate/],
		[
			'a repeated token in a chain',
			[onPage(head()), onPage(tail('a', { layoutOut: 'a' })), onPage(tail())],
			/Duplicate/,
		],
		['an explicit break after the head', [onPage(head(), end), onPage(tail())], /no match/],
		[
			'an explicit break before the continuation',
			[onPage(head()), onPage(end, tail())],
			/no match/,
		],
		['a skipped filler page', [onPage(head()), onPage(filler), onPage(tail())], /no match/],
		['a missing outgoing token', [onPage(blank), onPage(tail())], /no match/],
		['a missing incoming token', [onPage(head()), onPage(blank)], /no match/],
		['an unpaired peer', [onPage(blank), onPage(tail('a', { layoutIn: null }))], /peer must agree/],
		[
			'a continuation without peer',
			[onPage(head()), onPage(tail('a', { peer: false }))],
			/peer must agree/,
		],
		[
			'a continuation with nonzero indent',
			[onPage(head()), onPage(tail('a', { indent: 1 }))],
			/zero indentation/,
		],
		[
			'different paragraph alignment',
			[onPage(head()), onPage(tail('a', { align: 'center' }))],
			/alignment/,
		],
		[
			'different block types',
			[onPage(head()), onPage(title('Title', { layoutIn: 'a' }))],
			/block types/,
		],
		[
			'different heading levels',
			[onPage(title('One', { layoutOut: 'a' })), onPage(title('Two', { layoutIn: 'a', level: 3 }))],
			/heading levels/,
		],
	] as const)('rejects %s', (_label, pages, error) => {
		expect(() => encodeMarkedContent(markedDoc(...pages))).toThrow(error);
	});

	it('rejects an outgoing marker before the last block, even if both blocks reuse one node', () => {
		const repeated = head();
		const input = markedDoc(onPage(repeated, repeated), onPage(tail()));
		expect(() => encodeMarkedContent(input)).toThrow(/no match/);
	});

	it.each(['', '  ', 'x'.repeat(129), 123])('rejects invalid boundary token %j', (token) => {
		expect(() => prose('Bad token', { layoutOut: token })).toThrow(
			/nonblank layout boundary token/,
		);
	});

	it.each([
		['a nested split fragment', title('Nested', { layoutOut: 'a' }), /nested layout marker/],
		['a nested peer', tail('a', { layoutIn: null }), /nested layout marker/],
		['a nested filler', filler, /nested layout marker/],
		['a nested page', onPage(blank), /Unexpected node/],
	] as const)('rejects %s', (_label, nested, error) => {
		const quote = blockquote.createChecked(null, nested);
		expect(() => encodeMarkedContent(markedDoc(onPage(quote)))).toThrow(error);
	});

	it.each([
		{ type: 'paragraph', attrs: { layoutIn: null } },
		{ type: 'heading', attrs: { layoutOut: 'a' } },
		{ type: 'blockquote', content: [{ type: 'paragraph', attrs: { layoutFiller: false } }] },
		{ type: 'paragraph', layoutIn: null },
	])('rejects fixture metadata on decode: %j', (block) => {
		const encoded = JSON.stringify([block]);
		expect(() => decodeMarkedContent(encoded)).toThrow(/Unexpected attributes|Unexpected fields/);
	});
});
