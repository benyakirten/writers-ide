import { describe, expect, it } from 'vitest';
import type { Node } from 'prosemirror-model';
import { decodeChapter } from './document';
import {
	chapterPaginationProvenance,
	paginateChapterFrom,
	pagedChapterSchema,
	readPagedChapter,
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

	it('refuses unrepresentable formatting instead of stripping it', () => {
		const aligned = paragraph.create({ align: 'center' }, text('Centered'));
		const changedFiller = paragraph.create({ layoutFiller: true }, text('Typed into filler'));
		for (const block of [aligned, changedFiller]) {
			expect(() => readPagedChapter(model([block]))).toThrow('not supported');
		}
	});
});
