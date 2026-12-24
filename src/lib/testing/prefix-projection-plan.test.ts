import type { Attrs, Node } from 'prosemirror-model';
import { EditorState } from 'prosemirror-state';
import { describe, expect, it } from 'vitest';
import {
	encodeMarkedContent,
	markerSchema,
} from '../../../e2e/fixtures/word-processing/layout-marker-model';
import { planPrefixReuse } from '../../../e2e/fixtures/word-processing/prefix-projection-plan';

const { doc, page, paragraph, pageEnd, blockquote } = markerSchema.nodes;
const explicitBreak = pageEnd.createChecked();
const width = 520;

function prose(text: string, attrs?: Attrs): Node {
	return paragraph.createChecked(attrs, markerSchema.text(text));
}

function onPage(...blocks: Node[]): Node {
	return page.createChecked({ index: 0 }, blocks);
}

function layout(...pages: Node[]): Node {
	return doc.createChecked(null, pages);
}

function authored(...blocks: Node[]): Node {
	return layout(onPage(...blocks));
}

function sample() {
	const previousAuthored = authored(prose('Old prefix'), explicitBreak, prose('Shared suffix'));
	const nextAuthored = authored(
		prose('New prefix'),
		prose('Added block'),
		explicitBreak,
		prose('Shared suffix'),
	);
	const previousLayout = layout(
		onPage(prose('Old ', { layoutOut: 'prefix' })),
		onPage(prose('prefix', { layoutIn: 'prefix', peer: true, indent: 0 }), explicitBreak),
		onPage(prose('Shared ', { layoutOut: 'suffix' })),
		onPage(prose('suffix', { layoutIn: 'suffix', peer: true, indent: 0 })),
	);
	return { previousAuthored, nextAuthored, previousLayout };
}

function plan(previousAuthored: Node, nextAuthored: Node, previousLayout: Node) {
	return planPrefixReuse(previousAuthored, nextAuthored, previousLayout, width, width);
}

describe('prefix projection plan', () => {
	it('replaces all pages through the first break and keeps both old suffix pages by identity', () => {
		const { previousAuthored, nextAuthored, previousLayout } = sample();
		const result = plan(previousAuthored, nextAuthored, previousLayout);
		expect(result).not.toBeNull();
		if (!result) {
			throw new Error('Expected a reusable suffix');
		}

		expect(result.end).toBe(previousLayout.child(0).nodeSize + previousLayout.child(1).nodeSize);
		expect(result.suffixPages).toBe(2);
		expect(result.page.childCount).toBe(3);
		for (let index = 0; index < result.page.childCount; index++) {
			expect(result.page.child(index)).toBe(nextAuthored.child(0).child(index));
		}

		const state = EditorState.create({ doc: previousLayout });
		const transaction = state.tr.replaceWith(0, result.end, result.page);
		const updated = state.apply(transaction).doc;
		expect(updated.childCount).toBe(3);
		expect(updated.child(0)).toBe(result.page);
		expect(updated.child(1)).toBe(previousLayout.child(2));
		expect(updated.child(2)).toBe(previousLayout.child(3));
		expect(encodeMarkedContent(updated)).toBe(encodeMarkedContent(nextAuthored));
		expect(encodeMarkedContent(previousLayout)).toBe(encodeMarkedContent(previousAuthored));
	});

	it.each([
		[width, width - 1],
		[0, 0],
		[-1, -1],
		[Infinity, Infinity],
		[NaN, NaN],
	])('rejects widths %s and %s', (previousWidth, nextWidth) => {
		const { previousAuthored, nextAuthored, previousLayout } = sample();
		expect(
			planPrefixReuse(previousAuthored, nextAuthored, previousLayout, previousWidth, nextWidth),
		).toBeNull();
	});

	it.each([
		['changed text', [prose('Different suffix')]],
		['changed attributes', [prose('Shared suffix', { indent: 2 })]],
		['an inserted block', [prose('Shared suffix'), prose('More')]],
	] as const)('rejects a suffix with %s', (_label, suffix) => {
		const { previousAuthored, previousLayout } = sample();
		const nextAuthored = authored(prose('New prefix'), explicitBreak, ...suffix);
		expect(plan(previousAuthored, nextAuthored, previousLayout)).toBeNull();
	});

	it('requires a direct break in both authored documents', () => {
		const { nextAuthored, previousAuthored, previousLayout } = sample();
		const noBreak = authored(prose('Prefix'), prose('Shared suffix'));
		const quote = blockquote.createChecked(null, explicitBreak);
		const nestedBreak = authored(quote, prose('Shared suffix'));
		const nestedLayout = layout(onPage(quote), onPage(prose('Shared suffix')));
		expect(plan(previousAuthored, noBreak, previousLayout)).toBeNull();
		expect(plan(previousAuthored, nestedBreak, previousLayout)).toBeNull();
		expect(plan(nestedBreak, nextAuthored, nestedLayout)).toBeNull();
	});

	it('rejects the first old break if another direct block follows it on the same page', () => {
		const prefix = prose('Old prefix');
		const middle = prose('Between breaks');
		const suffix = prose('Shared suffix');
		const previousAuthored = authored(prefix, explicitBreak, middle, explicitBreak, suffix);
		const nextAuthored = authored(
			prose('New prefix'),
			explicitBreak,
			middle,
			explicitBreak,
			suffix,
		);
		const previousLayout = layout(
			onPage(prefix, explicitBreak, middle, explicitBreak),
			onPage(suffix),
		);
		expect(encodeMarkedContent(previousLayout)).toBe(encodeMarkedContent(previousAuthored));
		expect(plan(previousAuthored, nextAuthored, previousLayout)).toBeNull();
	});

	it('requires at least one page after the old break', () => {
		const previousAuthored = authored(prose('Old prefix'), explicitBreak);
		const nextAuthored = authored(prose('New prefix'), explicitBreak);
		expect(plan(previousAuthored, nextAuthored, previousAuthored)).toBeNull();
	});

	it.each([
		['filler', paragraph.createChecked({ layoutFiller: true })],
		['an unmatched marker', prose('Dirty prefix', { layoutOut: 'orphan' })],
		['a nested peer', blockquote.createChecked(null, prose('Peer', { peer: true }))],
		['an invalid block', paragraph.create(null, explicitBreak)],
	] as const)(
		'rejects %s in either authored snapshot without cleaning it',
		(_label, dirtyBlock) => {
			const { previousAuthored, nextAuthored, previousLayout } = sample();
			const dirty = authored(
				prose('Old prefix'),
				dirtyBlock,
				explicitBreak,
				prose('Shared suffix'),
			);
			const before = JSON.stringify(dirty.toJSON());
			expect(plan(dirty, nextAuthored, previousLayout)).toBeNull();
			expect(plan(previousAuthored, dirty, previousLayout)).toBeNull();
			expect(JSON.stringify(dirty.toJSON())).toBe(before);
		},
	);

	it('rejects a multi-page authored snapshot even when its encoded content matches', () => {
		const { previousAuthored, nextAuthored, previousLayout } = sample();
		const multiPage = layout(
			onPage(prose('Old prefix'), explicitBreak),
			onPage(prose('Shared suffix')),
		);
		expect(encodeMarkedContent(multiPage)).toBe(encodeMarkedContent(previousAuthored));
		expect(plan(multiPage, nextAuthored, previousLayout)).toBeNull();
		expect(plan(previousAuthored, multiPage, previousLayout)).toBeNull();
	});

	it('rejects a valid layout from a different authored revision', () => {
		const { previousAuthored, nextAuthored } = sample();
		const stale = layout(
			onPage(prose('Stale prefix'), explicitBreak),
			onPage(prose('Shared suffix')),
		);
		expect(plan(previousAuthored, nextAuthored, stale)).toBeNull();
	});

	it('rejects an old layout with unmatched markers', () => {
		const { previousAuthored, nextAuthored } = sample();
		const invalid = layout(
			onPage(prose('Old prefix'), explicitBreak),
			onPage(prose('Shared suffix', { layoutOut: 'orphan' })),
		);
		expect(plan(previousAuthored, nextAuthored, invalid)).toBeNull();
	});
});
