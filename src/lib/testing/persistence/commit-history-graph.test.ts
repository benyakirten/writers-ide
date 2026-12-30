import { expect, it } from 'vitest';
import { commitHistoryGraph } from '../../editor/local-project/revision-history/commit-history-graph';

it('keeps a linear history in one lane regardless of input order', () => {
	const a = { id: 'a', parent: null, title: 'A' };
	const b = { id: 'b', parent: 'a', title: 'B' };
	const c = { id: 'c', parent: 'b', title: 'C' };
	const graph = commitHistoryGraph([b, a, c]);
	expect(graph.width).toBe(14);
	expect(graph.rows.map(({ revision, lane }) => [revision.id, lane])).toEqual([
		['c', 0],
		['b', 0],
		['a', 0],
	]);
});

it('draws both continuations in separate lanes and joins them at their common parent', () => {
	const a = { id: 'a', parent: null, title: 'A' };
	const b = { id: 'b', parent: 'a', title: 'B' };
	const c = { id: 'c', parent: 'a', title: 'C' };
	const d = { id: 'd', parent: 'b', title: 'D' };
	const graph = commitHistoryGraph([c, a, d, b]);
	expect(graph).toEqual(commitHistoryGraph([b, a, c, d]));
	expect(graph.width).toBe(28);
	expect(graph.rows.map(({ revision, lane }) => [revision.id, lane])).toEqual([
		['c', 0],
		['d', 1],
		['b', 1],
		['a', 0],
	]);
	expect(graph.rows[2].paths).toContain('M 21 10 L 7 20');
	expect(graph.rows[3].paths).toEqual(['M 7 0 V 10']);
});
