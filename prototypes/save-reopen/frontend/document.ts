import { Schema } from 'prosemirror-model';
import type { Node } from 'prosemirror-model';
import { MAX_PAYLOAD_BYTES } from './protocol';
import type { Payload } from './protocol';

const schema = new Schema({
	nodes: {
		doc: { content: 'block+' },
		paragraph: {
			group: 'block',
			content: 'text*',
			parseDOM: [{ tag: 'p' }],
			toDOM: () => ['p', 0],
		},
		text: { group: 'inline' },
		page_break: {
			group: 'block',
			parseDOM: [{ tag: 'hr' }],
			toDOM: () => ['hr', { 'aria-label': 'Explicit page break' }],
		},
	},
	marks: {
		strong: {
			parseDOM: [{ tag: 'strong' }, { tag: 'b' }],
			toDOM: () => ['strong', 0],
		},
		em: {
			parseDOM: [{ tag: 'em' }, { tag: 'i' }],
			toDOM: () => ['em', 0],
		},
	},
});

const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { fatal: true });
export const MAX_DOCUMENT_SIZE = 8_192;

export function decodePayload(payload: Payload): string {
	return decoder.decode(Uint8Array.from(payload.bytes));
}

export function readDocument(payload: Payload): Node {
	const json: unknown = JSON.parse(decodePayload(payload));
	const doc = schema.nodeFromJSON(json);
	if (doc.type !== schema.topNodeType || doc.content.size > MAX_DOCUMENT_SIZE) {
		throw new Error('Unsupported document or document exceeds the fixture limit.');
	}
	doc.check();
	return doc;
}

export function serializeDocument(id: string, doc: Node): Payload {
	const bytes = encoder.encode(JSON.stringify(doc.toJSON()));
	if (bytes.length > MAX_PAYLOAD_BYTES) {
		throw new Error(`Document ${id} exceeds the fixture byte limit.`);
	}
	return { id, bytes: Array.from(bytes) };
}
