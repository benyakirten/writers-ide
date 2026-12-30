import { Fragment, type Node } from 'prosemirror-model';
import { EditorState } from 'prosemirror-state';
import { describe, expect, it } from 'vitest';
import { schema } from '$lib/editor/prosemirror/view/schema';
import { PageLayoutManager } from '$lib/editor/state/pagination/page-layout.svelte';
import {
	decodeAuthoredContent,
	encodeAuthoredContent,
} from '../../../../e2e/fixtures/word-processing/authored-content-probe';

const { doc, page, paragraph, blockquote, heading, pageEnd, horizontalRule, image, inlineBreak } =
	schema.nodes;

const center = { align: 'center', indent: 3 };
const continuation = { align: 'center', indent: 0, peer: true };

function text(value: string): Node {
	return paragraph.createChecked(null, schema.text(value));
}

function peer(attrs = continuation): Node {
	return paragraph.createChecked(attrs, schema.text('continued'));
}

function onPage(index: number, ...blocks: Node[]): Node {
	return page.createChecked({ index }, blocks);
}

function representations() {
	const bold = schema.marks.bold.create();
	const link = schema.marks.link.create({ href: 'https://example.test', title: 'Reference' });
	const italic = schema.marks.italic.create();
	const content = Fragment.fromArray([
		schema.text('marked text', [bold, link]),
		image.createChecked({ src: 'assets/map.png', alt: 'Map', title: 'Region' }, null, [link]),
		inlineBreak.createChecked(),
		schema.text('after the line break', [italic]),
	]);
	const title = heading.createChecked({ level: 2 }, schema.text('Chapter'));
	const quote = blockquote.createChecked(null, text('Nested paragraph'));
	const end = pageEnd.createChecked();
	const final = text('Next chapter');
	const whole = paragraph.createChecked(center, content);
	const unsplit = doc.createChecked(null, [onPage(0, title, whole, quote, end, final)]);
	const split = doc.createChecked(null, [
		onPage(20, title, whole.copy(content.cut(0, 3))),
		onPage(20, paragraph.createChecked(continuation, content.cut(3, 7))),
		onPage(-1, paragraph.createChecked(continuation, content.cut(7, 16))),
		onPage(17, paragraph.createChecked(continuation, content.cut(16)), quote, end),
		onPage(200, final),
	]);
	return { unsplit, split, title, whole, quote, end, final };
}

describe('authored content probe', () => {
	it('uses raw ProseMirror JSON as a baseline that preserves the automatic layout', () => {
		const { unsplit, split } = representations();
		const raw = JSON.stringify(split.toJSON());
		const reopened = schema.nodeFromJSON(JSON.parse(raw));
		reopened.check();
		expect(reopened.eq(split)).toBe(true);
		expect(raw).not.toBe(JSON.stringify(unsplit.toJSON()));
		expect(reopened.childCount).toBe(5);
		expect(reopened.child(1).attrs.index).toBe(20);
		expect(reopened.child(1).firstChild?.attrs.peer).toBe(true);
	});

	it('rejoins successive peers, preserving head attrs, marked runs, atoms, breaks and block structure', () => {
		const { unsplit, split, title, whole, quote, end, final } = representations();
		const before = JSON.stringify(split.toJSON());
		const encoded = encodeAuthoredContent(split);
		const reopened = decodeAuthoredContent(encoded);
		expect(encoded).toBe(encodeAuthoredContent(unsplit));
		expect(JSON.parse(encoded)).toEqual([
			title.toJSON(),
			{ ...whole.toJSON(), attrs: center },
			quote.toJSON(),
			end.toJSON(),
			{ ...final.toJSON(), attrs: { align: 'start', indent: 1 } },
		]);
		expect(reopened.eq(unsplit)).toBe(true);
		expect(encodeAuthoredContent(reopened)).toBe(encoded);
		expect(JSON.stringify(split.toJSON())).toBe(before);
	});

	it('keeps paragraphs across an automatic boundary separate unless the later one is a peer', () => {
		const first = text('First');
		const second = text('Second');
		const automatic = doc.createChecked(null, [onPage(99, first), onPage(99, second)]);
		const explicit = doc.createChecked(null, [
			onPage(0, first, pageEnd.createChecked()),
			onPage(1, second),
		]);
		const encoded = encodeAuthoredContent(automatic);
		const explicitEncoded = encodeAuthoredContent(explicit);
		expect(
			decodeAuthoredContent(encoded).eq(doc.createChecked(null, onPage(0, first, second))),
		).toBe(true);
		expect(explicitEncoded).not.toBe(encoded);
		expect(decodeAuthoredContent(explicitEncoded).firstChild?.child(1).type).toBe(pageEnd);
	});

	it('cannot distinguish a real reunion filler from an authored blank, so preserves both', () => {
		const head = paragraph.createChecked(center, schema.text('Head '));
		const first = onPage(0, head);
		const second = onPage(1, peer());
		const layout = new PageLayoutManager();
		const state = EditorState.create({ doc: doc.createChecked(null, [first, second]) });
		const tr = state.tr;
		const pageEl = document.createElement('div');
		layout.reunitePeeredParagraphs(
			tr,
			{ pageEl, pageNode: first, pageOffset: 0 },
			{ pageEl, pageNode: second, pageOffset: first.nodeSize },
		);
		const authoredBlank = paragraph.createChecked();
		const reunitedHead = paragraph.createChecked(center, schema.text('Head continued'));
		const authored = doc.createChecked(null, [onPage(0, reunitedHead), onPage(1, authoredBlank)]);
		tr.doc.check();
		expect(tr.doc.eq(authored)).toBe(true);
		const encoded = encodeAuthoredContent(tr.doc);
		expect(encoded).toBe(encodeAuthoredContent(authored));
		expect(encoded).not.toBe(encodeAuthoredContent(state.doc));
		const reopened = decodeAuthoredContent(encoded);
		expect(reopened.eq(doc.createChecked(null, onPage(0, reunitedHead, authoredBlank)))).toBe(true);
	});

	it('keeps a document containing only authored blank paragraphs', () => {
		const blank = paragraph.createChecked();
		const input = doc.createChecked(null, [onPage(15, blank), onPage(16, blank)]);
		const reopened = decodeAuthoredContent(encodeAuthoredContent(input));
		expect(reopened.eq(doc.createChecked(null, onPage(0, blank, blank)))).toBe(true);
	});

	it.each([
		['first-page peer', [onPage(0, peer())], /must start a later page/],
		[
			'peer after a same-page block',
			[onPage(0, text('first')), onPage(1, text('second'), peer())],
			/must start a later page/,
		],
		[
			'peer after a page break',
			[onPage(0, text('first'), pageEnd.createChecked()), onPage(1, peer())],
			/after a direct paragraph/,
		],
		[
			'peer after a non-paragraph',
			[onPage(0, horizontalRule.createChecked()), onPage(1, peer())],
			/after a direct paragraph/,
		],
		[
			'different alignment',
			[onPage(0, text('first')), onPage(1, peer())],
			/incompatible alignment/,
		],
		[
			'nonzero indentation',
			[onPage(0, text('first')), onPage(1, peer({ ...continuation, indent: 1 }))],
			/zero indentation/,
		],
		['nested peer', [onPage(0, blockquote.createChecked(null, peer()))], /Unexpected peer/],
		[
			'nested page',
			[onPage(0, blockquote.createChecked(null, onPage(1, text('nested'))))],
			/Unexpected node/,
		],
		['empty page', [page.create()], /Invalid content/],
	] as const)('rejects %s when encoding', (_label, pages, error) => {
		expect(() => encodeAuthoredContent(doc.create(null, pages))).toThrow(error);
	});

	it.each([
		['non-array payload', {}, /nonempty array/],
		['empty payload', [], /nonempty array/],
		['top-level inline node', [{ type: 'text', text: 'inline' }], /Invalid content/],
		['unknown block', [{ type: 'unknown' }], /Unknown or malformed node/],
		[
			'retained page wrapper',
			[{ type: 'page', content: [{ type: 'paragraph' }] }],
			/Unexpected node/,
		],
		[
			'nested page wrapper',
			[{ type: 'blockquote', content: [{ type: 'page', content: [{ type: 'paragraph' }] }] }],
			/Unexpected node/,
		],
		['top-level peer', [{ type: 'paragraph', attrs: { peer: true } }], /Unexpected peer/],
		[
			'nested peer',
			[{ type: 'blockquote', content: [{ type: 'paragraph', attrs: { peer: true } }] }],
			/Unexpected peer/,
		],
		['invalid peer attribute', [{ type: 'paragraph', attrs: { peer: 'true' } }], /peer/],
		[
			'malformed children',
			[{ type: 'paragraph', content: false }],
			/array of authored child nodes/,
		],
		[
			'children hidden on a text node',
			[
				{
					type: 'paragraph',
					content: [{ type: 'text', text: 'visible', content: [{ type: 'page' }] }],
				},
			],
			/Unexpected fields/,
		],
		[
			'unknown mark',
			[
				{
					type: 'paragraph',
					content: [{ type: 'text', text: 'marked', marks: [{ type: 'unknown' }] }],
				},
			],
			/Unknown or malformed mark/,
		],
		[
			'unknown attribute',
			[{ type: 'paragraph', attrs: { pageIndex: 1 } }],
			/Unexpected attributes/,
		],
	] as const)('rejects %s when decoding', (_label, value, error) => {
		expect(() => decodeAuthoredContent(JSON.stringify(value))).toThrow(error);
	});
});
