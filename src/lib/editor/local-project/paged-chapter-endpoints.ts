import type { Node, ResolvedPos } from 'prosemirror-model';

export type AuthoredEndpoint = {
	chapter: string;
	block: number;
	offset: number;
	affinity: 'before' | 'after';
};

export type AuthoredSelection = {
	anchor: AuthoredEndpoint;
	head: AuthoredEndpoint;
	bodies: ReadonlyMap<string, Node>;
	direction: number;
};

function* textFragments(doc: Node) {
	let chapter: string | undefined;
	let block = -1;
	let offset = 0;
	let pageStart = 0;
	for (const page of doc.children) {
		const marker = page.attrs.chapterStart;
		if (typeof marker === 'string') {
			chapter = marker;
			block = -1;
		}
		let position = pageStart + 1;
		for (const node of page.children) {
			if (chapter !== undefined && !node.attrs.layoutFiller) {
				if (node.attrs.layoutIn == null) {
					block++;
					offset = 0;
				}
				if (node.isTextblock) {
					yield { chapter, block, offset, position: position + 1, size: node.content.size };
					offset += node.content.size;
				}
			}
			position += node.nodeSize;
		}
		pageStart += page.nodeSize;
	}
}

// These helpers take verified projections of the same authored content.
export function captureEndpoint(position: ResolvedPos): AuthoredEndpoint | undefined {
	if (position.depth !== 2 || !position.parent.isTextblock) {
		return;
	}
	const start = position.start();
	for (const fragment of textFragments(position.doc)) {
		if (fragment.position === start) {
			return {
				chapter: fragment.chapter,
				block: fragment.block,
				offset: fragment.offset + position.parentOffset,
				affinity: position.parentOffset === 0 ? 'after' : 'before',
			};
		}
	}
}

export function restoreEndpoint(doc: Node, endpoint: AuthoredEndpoint): number | undefined {
	let fallback: number | undefined;
	for (const fragment of textFragments(doc)) {
		if (fragment.chapter !== endpoint.chapter || fragment.block !== endpoint.block) {
			continue;
		}
		const local = endpoint.offset - fragment.offset;
		if (local < 0 || local > fragment.size) {
			continue;
		}
		const position = fragment.position + local;
		if (endpoint.affinity === 'before' || local < fragment.size) {
			return position;
		}
		fallback = position;
	}
	return fallback;
}

function uniqueBlockIndex(chapter: Node, block: Node): number | undefined {
	let match: number | undefined;
	for (const [index, candidate] of chapter.children.entries()) {
		if (!candidate.eq(block)) {
			continue;
		}
		if (match !== undefined) {
			return;
		}
		match = index;
	}
	return match;
}

export function matchRevisionEndpoint(
	endpoint: AuthoredEndpoint,
	before: ReadonlyMap<string, Node>,
	after: ReadonlyMap<string, Node>,
): AuthoredEndpoint | undefined {
	const source = before.get(endpoint.chapter);
	const target = after.get(endpoint.chapter);
	const block = source?.maybeChild(endpoint.block);
	if (!source || !target || !block?.isTextblock || endpoint.offset > block.content.size) {
		return;
	}
	if (source.eq(target)) {
		return endpoint;
	}
	// A block index is meaningful on its own only when the chapter is unchanged.
	if (uniqueBlockIndex(source, block) !== endpoint.block) {
		return;
	}
	const index = uniqueBlockIndex(target, block);
	return index === undefined ? undefined : { ...endpoint, block: index };
}
