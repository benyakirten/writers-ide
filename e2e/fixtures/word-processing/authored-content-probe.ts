import { Fragment, Mark, type Node } from 'prosemirror-model';
import { INDENT_MIN } from '$lib/editor/prosemirror/view/constants';
import { schema } from '$lib/editor/prosemirror/view/schema';

const { doc: docType, page: pageType, paragraph: paragraphType } = schema.nodes;

type Block = { head: Node; peers?: Node[] };

function checkBlock(block: Node, allowDirectPeer: boolean): void {
	function checkNode(node: Node, allowPeer: boolean): void {
		if (
			schema.nodes[node.type.name] !== node.type ||
			node.type === pageType ||
			node.type === docType
		) {
			throw new Error(`Unexpected node in authored block: ${node.type.name}`);
		}
		if (!allowPeer && node.type === paragraphType && node.attrs.peer === true) {
			throw new Error('Unexpected peer outside a direct page boundary');
		}
	}

	checkNode(block, allowDirectPeer);
	block.descendants((node) => checkNode(node, false));
}

function appendPeer(block: Block, peer: Node): void {
	const { head } = block;
	if (peer.attrs.indent !== INDENT_MIN) {
		throw new Error('Peer paragraph must have zero indentation');
	}
	if (head.attrs.align !== peer.attrs.align || !Mark.sameSet(head.marks, peer.marks)) {
		throw new Error('Peer paragraph has incompatible alignment or marks');
	}
	block.peers ??= [];
	block.peers.push(peer);
}

function blockToJSON({ head, peers }: Block): unknown {
	let block = head;
	if (peers) {
		const inline: Node[] = [];
		const appendInline = (node: Node) => {
			node.forEach((child) => {
				inline.push(child);
			});
		};
		appendInline(head);
		peers.forEach(appendInline);
		block = head.copy(Fragment.fromArray(inline));
	}
	const json = block.toJSON();
	if (block.type === paragraphType) {
		const { peer: _peer, ...attrs } = block.attrs;
		json.attrs = attrs;
	}
	return json;
}

// This compares fixture documents, not session state or a production storage format.
export function encodeAuthoredContent(doc: Node): string {
	if (doc.type !== docType || doc.marks.length > 0) {
		throw new Error('Expected an unmarked document from the current editor schema');
	}
	doc.check();
	const blocks: Block[] = [];
	for (let pageIndex = 0; pageIndex < doc.childCount; pageIndex++) {
		const page = doc.child(pageIndex);
		if (page.marks.length > 0) {
			throw new Error('Unexpected marks on an automatic page wrapper');
		}
		const previous = pageIndex > 0 ? doc.child(pageIndex - 1).lastChild : null;
		for (let blockIndex = 0; blockIndex < page.childCount; blockIndex++) {
			const block = page.child(blockIndex);
			checkBlock(block, true);
			if (block.type === paragraphType && block.attrs.peer === true) {
				const entry = blocks.at(-1);
				if (blockIndex !== 0 || previous?.type !== paragraphType || !entry) {
					throw new Error('Peer paragraph must start a later page after a direct paragraph');
				}
				appendPeer(entry, block);
			} else {
				// A reunion filler and an authored blank can have exactly the same node data.
				blocks.push({ head: block });
			}
		}
	}
	return JSON.stringify(blocks.map(blockToJSON));
}

function isRecord(value: unknown): value is Record<string, unknown> {
	return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function checkJSONAttrs(value: unknown, declared: object = {}): void {
	if (value === undefined) {
		return;
	}
	if (!isRecord(value) || Object.keys(value).some((key) => !Object.hasOwn(declared, key))) {
		throw new Error('Unexpected attributes in authored JSON');
	}
}

function checkMarkJSON(value: unknown): void {
	if (
		!isRecord(value) ||
		typeof value.type !== 'string' ||
		!Object.hasOwn(schema.marks, value.type)
	) {
		throw new Error('Unknown or malformed mark in authored JSON');
	}
	if (Object.keys(value).some((key) => key !== 'type' && key !== 'attrs')) {
		throw new Error('Unexpected fields in authored mark JSON');
	}
	checkJSONAttrs(value.attrs, schema.marks[value.type].spec.attrs);
}

// ProseMirror's JSON reader can silently discard fields. Reject those before loading.
function checkNodeJSON(value: unknown): void {
	if (
		!isRecord(value) ||
		typeof value.type !== 'string' ||
		!Object.hasOwn(schema.nodes, value.type)
	) {
		throw new Error('Unknown or malformed node in authored JSON');
	}
	const type = schema.nodes[value.type];
	const allowed = type.isText ? ['type', 'text', 'marks'] : ['type', 'attrs', 'content', 'marks'];
	if (Object.keys(value).some((key) => !allowed.includes(key))) {
		throw new Error('Unexpected fields in authored node JSON');
	}
	checkJSONAttrs(value.attrs, type.spec.attrs);
	if (value.marks !== undefined) {
		if (!Array.isArray(value.marks)) {
			throw new Error('Expected an array of authored marks');
		}
		value.marks.forEach(checkMarkJSON);
	}
	if (value.content !== undefined) {
		if (!Array.isArray(value.content)) {
			throw new Error('Expected an array of authored child nodes');
		}
		value.content.forEach(checkNodeJSON);
	}
}

export function decodeAuthoredContent(encoded: string, onParsed?: () => void): Node {
	const json: unknown = JSON.parse(encoded);
	onParsed?.();
	if (!Array.isArray(json) || json.length === 0) {
		throw new Error('Expected a nonempty array of authored blocks');
	}
	const blocks = json.map((value) => {
		checkNodeJSON(value);
		const block = schema.nodeFromJSON(value);
		checkBlock(block, false);
		return block;
	});
	const page = pageType.createChecked({ index: 0 }, blocks);
	const doc = docType.createChecked(null, page);
	doc.check();
	return doc;
}
