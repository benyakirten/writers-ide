import { Fragment, Mark, Schema, type Node } from 'prosemirror-model';
import { INDENT_MIN } from '$lib/editor/prosemirror/view/constants';
import { schema } from '$lib/editor/prosemirror/view/schema';
import { decodeAuthoredContent } from './authored-content-probe';

function checkBoundaryToken(value: unknown): void {
	if (value === null) {
		return;
	}
	if (typeof value !== 'string' || value.length > 128 || value.trim().length === 0) {
		throw new Error('Expected a nonblank layout boundary token of at most 128 characters');
	}
}

const boundaryAttr = { default: null, validate: checkBoundaryToken };
const boundaryAttrs = { layoutIn: boundaryAttr, layoutOut: boundaryAttr };
const { paragraph, heading } = schema.nodes;
const nodesWithParagraph = schema.spec.nodes.update('paragraph', {
	...paragraph.spec,
	attrs: {
		...paragraph.spec.attrs,
		...boundaryAttrs,
		layoutFiller: { default: false, validate: 'boolean' },
	},
});
const nodes = nodesWithParagraph
	.update('heading', {
		...heading.spec,
		attrs: { ...heading.spec.attrs, ...boundaryAttrs },
	})
	.addToEnd('chapterBoundary', {
		group: 'block',
		selectable: false,
		attrs: { nextId: { validate: 'string' } },
		toDOM: () => ['hr', { 'data-trial-chapter-boundary': '', 'aria-label': 'Chapter boundary' }],
	});

export const markerSchema = new Schema({ ...schema.spec, nodes });

const markerNodes = markerSchema.nodes;
const untouchedFiller = markerNodes.paragraph.create({ layoutFiller: true });

export function isUntouchedLayoutFiller(block: Node): boolean {
	return block.eq(untouchedFiller);
}

type AuthoredBlock = { head: Node; tails?: Node[] };
type BlockJSON = { type: string; attrs?: Record<string, unknown>; content?: BlockJSON[] };

function checkFixtureNode(node: Node): void {
	if (markerNodes[node.type.name] !== node.type) {
		throw new Error(`Unexpected node from another schema: ${node.type.name}`);
	}
	const foreignMark = node.marks.find((mark) => markerSchema.marks[mark.type.name] !== mark.type);
	if (foreignMark) {
		throw new Error(`Unexpected mark from another schema: ${foreignMark.type.name}`);
	}
}

function checkAuthoredBlock(block: Node): void {
	function checkNode(node: Node, nested: boolean): void {
		checkFixtureNode(node);
		if (node.type === markerNodes.page || node.type === markerNodes.doc) {
			throw new Error(`Unexpected node in authored block: ${node.type.name}`);
		}
		if (
			nested &&
			(node.attrs.layoutIn != null ||
				node.attrs.layoutOut != null ||
				node.attrs.layoutFiller === true ||
				node.attrs.peer === true)
		) {
			throw new Error('Unexpected nested layout marker or peer');
		}
	}

	checkNode(block, false);
	block.descendants((node) => checkNode(node, true));
}

function checkPair(left: Node, right: Node): void {
	if (left.type !== right.type || !Mark.sameSet(left.marks, right.marks)) {
		throw new Error('Layout pair has incompatible block types or marks');
	}
	if (right.type === markerNodes.paragraph) {
		if (right.attrs.indent !== INDENT_MIN) {
			throw new Error('Peer paragraph must have zero indentation');
		}
		if (left.attrs.align !== right.attrs.align) {
			throw new Error('Layout pair has incompatible paragraph alignment');
		}
	} else if (left.attrs.level !== right.attrs.level) {
		throw new Error('Layout pair has incompatible heading levels');
	}
}

function stripLayoutAttrs(json: BlockJSON, direct: boolean): void {
	if (json.attrs && (json.type === 'paragraph' || json.type === 'heading')) {
		const { layoutIn: _in, layoutOut: _out, layoutFiller: _filler, ...attrs } = json.attrs;
		if (direct && json.type === 'paragraph') {
			delete attrs.peer;
		}
		json.attrs = attrs;
	}
	for (const child of json.content ?? []) {
		stripLayoutAttrs(child, false);
	}
}

function blockToJSON({ head, tails }: AuthoredBlock): BlockJSON {
	let block = head;
	if (tails) {
		const inline: Node[] = [];
		function appendInline(fragment: Node): void {
			fragment.forEach((child) => {
				inline.push(child);
			});
		}
		appendInline(head);
		tails.forEach(appendInline);
		block = head.copy(Fragment.fromArray(inline));
	}
	const json: BlockJSON = block.toJSON();
	stripLayoutAttrs(json, true);
	return json;
}

function firstContentIndex(page: Node): number {
	let index = 0;
	while (index < page.childCount && isUntouchedLayoutFiller(page.child(index))) {
		index++;
	}
	return index;
}

function lastContentIndex(page: Node): number {
	let index = page.childCount - 1;
	while (index >= 0 && isUntouchedLayoutFiller(page.child(index))) {
		index--;
	}
	return index;
}

// This reads a known instrumented snapshot. It cannot detect splits that were never marked.
export function encodeMarkedContent(doc: Node): string {
	if (doc.type !== markerNodes.doc || doc.marks.length > 0) {
		throw new Error('Expected an unmarked document from markerSchema');
	}
	doc.check();
	const blocks: AuthoredBlock[] = [];
	const seen = new Set<string>();
	let previous: Node | null = null;
	for (let pageIndex = 0; pageIndex < doc.childCount; pageIndex++) {
		const page = doc.child(pageIndex);
		if (page.type !== markerNodes.page || page.marks.length > 0) {
			throw new Error('Expected an unmarked page from markerSchema');
		}
		const first = firstContentIndex(page);
		const last = lastContentIndex(page);
		const nextPage = doc.maybeChild(pageIndex + 1);
		const next = nextPage?.maybeChild(firstContentIndex(nextPage));
		for (let blockIndex = 0; blockIndex < page.childCount; blockIndex++) {
			const block = page.child(blockIndex);
			checkAuthoredBlock(block);
			if (block.attrs.layoutFiller === true) {
				if (!isUntouchedLayoutFiller(block)) {
					throw new Error('Marked layout filler has changed');
				}
				continue;
			}
			const incoming: string | null = block.attrs.layoutIn ?? null;
			const outgoing: string | null = block.attrs.layoutOut ?? null;
			if (block.type === markerNodes.paragraph && block.attrs.peer !== (incoming !== null)) {
				throw new Error('Paragraph peer must agree with its incoming layout token');
			}
			if (outgoing !== null && (blockIndex !== last || next?.attrs.layoutIn !== outgoing)) {
				throw new Error('Outgoing layout token has no match at the next direct page boundary');
			}
			if (incoming === null) {
				blocks.push({ head: block });
				continue;
			}
			const entry = blocks.at(-1);
			if (blockIndex !== first || !previous || previous.attrs.layoutOut !== incoming || !entry) {
				throw new Error('Incoming layout token has no match at the previous direct page boundary');
			}
			if (seen.has(incoming)) {
				throw new Error('Duplicate layout boundary token');
			}
			seen.add(incoming);
			checkPair(previous, block);
			entry.tails ??= [];
			entry.tails.push(block);
		}
		previous = last >= 0 ? page.child(last) : null;
	}
	// The baseline decoder requires a nonempty authored page. Do not invent an authored blank.
	if (blocks.length === 0) {
		throw new Error('Cannot encode an all-filler document');
	}
	return JSON.stringify(blocks.map(blockToJSON));
}

function toMarkerSchema(authored: Node): Node {
	const bootstrap = markerSchema.nodeFromJSON(authored.toJSON());
	bootstrap.check();
	return bootstrap;
}

export type DecodePhase = 'parse' | 'authored' | 'projection';
interface DecodeObserver {
	(phase: DecodePhase, ms: number): void;
}

export function decodeMarkedContent(encoded: string, measure?: DecodeObserver): Node {
	if (!measure) {
		const authored = decodeAuthoredContent(encoded);
		return toMarkerSchema(authored);
	}
	const start = performance.now();
	let parsedAt = start;
	function recordParse(): void {
		parsedAt = performance.now();
	}
	const authored = decodeAuthoredContent(encoded, recordParse);
	const authoredAt = performance.now();
	const bootstrap = toMarkerSchema(authored);
	const projectedAt = performance.now();
	measure('parse', parsedAt - start);
	measure('authored', authoredAt - parsedAt);
	measure('projection', projectedAt - authoredAt);
	return bootstrap;
}
