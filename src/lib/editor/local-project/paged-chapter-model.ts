import { Schema, type Node } from 'prosemirror-model';
import { nodes } from '../prosemirror/view/nodes';
import type { PageLayoutProvenance } from '../state/page-layout.svelte';
import { authoredSchema } from './document';

const continuation = { layoutIn: { default: null }, layoutOut: { default: null } };

export const pagedChapterSchema = new Schema({
	nodes: {
		doc: nodes.doc,
		page: nodes.page,
		paragraph: {
			...nodes.paragraph,
			parseDOM: authoredSchema.nodes.paragraph.spec.parseDOM,
			attrs: { ...nodes.paragraph.attrs, ...continuation, layoutFiller: { default: false } },
		},
		heading: { ...nodes.heading, attrs: { ...nodes.heading.attrs, ...continuation } },
		text: nodes.text,
		pageEnd: nodes.pageEnd,
	},
	marks: authoredSchema.spec.marks,
});

export function paginateChapterFrom(doc: Node): Node {
	const blocks: Node[] = [];
	doc.forEach((block) => blocks.push(pagedChapterSchema.nodeFromJSON(block.toJSON())));
	const page = pagedChapterSchema.nodes.page.createChecked(null, blocks);
	return pagedChapterSchema.topNodeType.createChecked(null, page);
}

const filler = pagedChapterSchema.nodes.paragraph.create({ layoutFiller: true });
const defaultIndent = pagedChapterSchema.nodes.paragraph.create().attrs.indent;

function canReunite(left: Node, right: Node): boolean {
	return (
		left.isTextblock &&
		left.type === right.type &&
		typeof left.attrs.layoutOut === 'string' &&
		left.attrs.layoutOut === right.attrs.layoutIn &&
		(left.type.name === 'heading'
			? left.attrs.level === right.attrs.level
			: left.attrs.align === right.attrs.align)
	);
}

export function chapterPaginationProvenance(): PageLayoutProvenance {
	let split = 0;
	return {
		createFiller: () => filler,
		isUntouchedFiller: (block) => block.eq(filler),
		recordSplit(tr, left, right) {
			const head = tr.doc.nodeAt(left);
			const tail = tr.doc.nodeAt(right);
			if (!head?.isTextblock || !tail || head.type !== tail.type) {
				throw new Error('Expected a paginated chapter text block.');
			}
			split++;
			const token = `chapter-page-${split}`;
			tr.setNodeAttribute(left, 'layoutOut', token);
			tr.setNodeAttribute(right, 'layoutIn', token);
			if (tail.type.name === 'paragraph') {
				tr.setNodeAttribute(right, 'peer', true);
				tr.setNodeAttribute(right, 'indent', 0);
			}
		},
		canReunite,
		recordReunion(tr, left, right) {
			tr.setNodeAttribute(left, 'layoutOut', right.attrs.layoutOut);
		},
	};
}

export function readPagedChapter(doc: Node): Node {
	const blocks: Node[] = [];
	const used = new Set<string>();
	let pending: Node | undefined;
	let last: Node | undefined;

	function append(block: Node): void {
		if (block.eq(filler)) {
			return;
		}
		const { layoutIn, layoutOut, layoutFiller, align, indent, peer } = block.attrs;
		const continuation = layoutIn != null;
		if (
			layoutFiller ||
			(block.type.name === 'paragraph' &&
				(align !== 'start' ||
					(continuation ? indent !== 0 || !peer : indent !== defaultIndent || peer)))
		) {
			throw new Error('Paragraph formatting is not supported by the project format.');
		}
		if (continuation !== !!pending || (pending && (!last || !canReunite(last, block)))) {
			throw new Error('Unmatched page continuation.');
		}
		if (layoutOut != null) {
			if (typeof layoutOut !== 'string' || used.has(layoutOut)) {
				throw new Error('Invalid page continuation.');
			}
			used.add(layoutOut);
		}
		const logical = pending ? pending.copy(pending.content.append(block.content)) : block;
		if (layoutOut != null) {
			pending = logical;
			last = block;
			return;
		}
		const json = logical.toJSON();
		if (logical.type.name === 'paragraph') {
			delete json.attrs;
		} else if (logical.type.name === 'heading') {
			json.attrs = { level: logical.attrs.level };
		}
		blocks.push(authoredSchema.nodeFromJSON(json));
		pending = undefined;
		last = undefined;
	}

	doc.forEach((page) => page.forEach(append));
	if (pending) {
		throw new Error('Missing page continuation.');
	}
	const authored = authoredSchema.topNodeType.createChecked(null, blocks);
	authored.check();
	return authored;
}
