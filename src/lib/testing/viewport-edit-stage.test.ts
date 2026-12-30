import type { Node } from 'prosemirror-model';
import { describe, expect, it } from 'vitest';
import {
	encodeMarkedContent,
	markerSchema,
} from '../../../e2e/fixtures/word-processing/layout-marker-model';
import {
	planViewportEditStage,
	restoreViewportEditStage,
} from '../../../e2e/fixtures/word-processing/viewport-edit-stage';

const { doc, page, paragraph, pageEnd } = markerSchema.nodes;
const para = (text: string, attrs?: object) =>
	paragraph.createChecked(attrs, markerSchema.text(text));
const paged = (...pages: Node[][]) =>
	doc.createChecked(
		null,
		pages.map((blocks, index) => page.createChecked({ index }, blocks)),
	);

function sample() {
	const first = para('First.');
	const next = para('Next.');
	const opening = para('Opening.');
	const edited = para('Edited.');
	const explicitBreak = pageEnd.create();
	const tail = para('Still here.');
	const layout = paged([first], [next], [opening, explicitBreak], [tail]);
	const authored = paged([first, next, edited, explicitBreak, tail]);
	const caret = first.nodeSize + next.nodeSize + 3;
	return {
		layout,
		authored,
		first,
		next,
		edited,
		explicitBreak,
		tail,
		caret,
		firstAffectedPage: 2,
		validTo: 4,
	};
}

describe('the viewport edit stage planner', () => {
	it('keeps the verified leading page and the entire suffix in full staging', () => {
		const input = sample();
		const plan = planViewportEditStage(input);
		expect(plan.initial.child(0)).toBe(input.layout.child(0));
		expect(plan.from).toBe(1);
		expect(plan.leading.childCount).toBe(0);
		expect(plan.unmounted.childCount).toBe(0);
		expect(encodeMarkedContent(plan.initial)).toBe(encodeMarkedContent(input.authored));
		expect(restoreViewportEditStage(plan.initial, plan)).toBe(plan.initial);
	});

	it('restores the omitted pages and absolute indexes after local staging', () => {
		const input = sample();
		const plan = planViewportEditStage({ ...input, pasteStage: 'local' });
		expect(plan.from).toBe(0);
		expect(plan.initial.childCount).toBe(1);
		expect(plan.leading.firstChild).toBe(input.layout.child(0));
		expect(plan.unmounted.firstChild).toBe(input.tail);
		const measured = paged([input.next], [input.edited, input.explicitBreak]);
		const restored = restoreViewportEditStage(measured, plan);
		expect(restored.child(0)).toBe(input.layout.child(0));
		const indexes: number[] = [];
		restored.forEach((node) => indexes.push(node.attrs.index));
		expect(indexes).toEqual([0, 1, 2, 3]);
		expect(restored.child(3).firstChild).toBe(input.tail);
		expect(encodeMarkedContent(restored)).toBe(encodeMarkedContent(input.authored));
	});

	it('does not retain pages when their geometry was invalidated', () => {
		const input = sample();
		const plan = planViewportEditStage({ ...input, validTo: 0, pasteStage: 'local' });
		expect(plan.from).toBe(0);
		expect(plan.leading.childCount).toBe(0);
		expect(plan.initial.firstChild?.firstChild).toBe(input.first);
	});

	it('does not keep a leading page that ends inside a split paragraph', () => {
		const layout = paged(
			[para('Split ', { layoutOut: 'pair' })],
			[para('paragraph.', { layoutIn: 'pair', peer: true, indent: 0 })],
			[para('Edited.')],
		);
		const authored = paged([para('Split paragraph.'), para('Edited.')]);
		const plan = planViewportEditStage({
			layout,
			authored,
			firstAffectedPage: 2,
			validTo: 3,
			caret: 22,
			pasteStage: 'local',
		});
		expect(plan.leading.childCount).toBe(0);
		expect(plan.unmounted.childCount).toBe(0);
		expect(encodeMarkedContent(plan.initial)).toBe(encodeMarkedContent(authored));
	});

	it('refuses to restore the omitted suffix if the stage lost the explicit break', () => {
		const input = sample();
		const plan = planViewportEditStage({ ...input, pasteStage: 'through-break' });
		expect(plan.leading.childCount).toBe(0);
		expect(plan.unmounted.firstChild).toBe(input.tail);
		const missingBreak = paged([input.first], [input.next], [input.edited]);
		expect(() => restoreViewportEditStage(missingBreak, plan)).toThrow('lost the explicit break');
	});
});
