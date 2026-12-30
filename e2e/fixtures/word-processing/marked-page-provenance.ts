import type { Node, NodeType } from 'prosemirror-model';
import type { Transaction } from 'prosemirror-state';
import { INDENT_MIN } from '$lib/editor/prosemirror/view/constants';
import type { PageLayoutProvenance } from '$lib/editor/state/pagination/page-layout.svelte';
import { isUntouchedLayoutFiller, markerSchema } from './layout-marker-model';

const { paragraph, heading } = markerSchema.nodes;

export function createMarkedPageProvenance() {
	const counts = { blanks: 0, splits: 0, reunions: 0 };

	function createFiller(type: NodeType): Node {
		if (type !== paragraph) {
			throw new Error('Expected a paragraph from the marked schema');
		}
		counts.blanks++;
		return type.create({ layoutFiller: true });
	}

	function recordSplit(tr: Transaction, left: number, right: number): void {
		const head = tr.doc.nodeAt(left);
		const tail = tr.doc.nodeAt(right);
		if (
			!head ||
			!tail ||
			head.type !== tail.type ||
			(head.type !== paragraph && head.type !== heading)
		) {
			throw new Error('Expected two fragments of a marked paragraph or heading');
		}
		counts.splits++;
		const boundary = `paginator-${counts.splits}`;
		tr.setNodeAttribute(left, 'layoutOut', boundary);
		tr.setNodeAttribute(right, 'layoutIn', boundary);
		if (tail.type === paragraph) {
			tr.setNodeAttribute(right, 'peer', true);
			tr.setNodeAttribute(right, 'indent', INDENT_MIN);
		}
	}

	function canReunite(left: Node, right: Node): boolean {
		if (
			left.type !== right.type ||
			!left.attrs.layoutOut ||
			left.attrs.layoutOut !== right.attrs.layoutIn
		) {
			return false;
		}
		return left.type === paragraph
			? left.attrs.align === right.attrs.align
			: left.type === heading && left.attrs.level === right.attrs.level;
	}

	function recordReunion(tr: Transaction, left: number, right: Node): void {
		counts.reunions++;
		tr.setNodeAttribute(left, 'layoutOut', right.attrs.layoutOut);
	}

	const hooks: PageLayoutProvenance = {
		createFiller,
		isUntouchedFiller: isUntouchedLayoutFiller,
		recordSplit,
		canReunite,
		recordReunion,
	};
	return { hooks, counts };
}
