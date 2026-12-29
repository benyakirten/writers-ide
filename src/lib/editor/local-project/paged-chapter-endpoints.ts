import type { Node, ResolvedPos } from 'prosemirror-model';

export type AuthoredEndpoint = {
	chapter: string;
	block: number;
	offset: number;
	affinity: 'before' | 'after';
};

export type HistoryCaret = {
	before: AuthoredEndpoint | undefined;
	after: AuthoredEndpoint | undefined;
};

export type AuthoredSelection = {
	anchor: AuthoredEndpoint;
	head: AuthoredEndpoint;
	bodies: ReadonlyMap<string, Node>;
	direction: number;
};

export function sameCaret(a: AuthoredEndpoint, b: AuthoredEndpoint): boolean {
	return a.chapter === b.chapter && a.block === b.block && a.offset === b.offset;
}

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

// Verify one authored split. Across revisions, typing can add text on either side of the break.
export function paragraphSplitOffset(
	joined: Node,
	split: Node,
	index: number,
	{ rightInsertionSize = 0, allowLeftInsertion = false } = {},
): number | undefined {
	if (index < 0 || split.childCount !== joined.childCount + 1) {
		return;
	}
	const original = joined.maybeChild(index);
	const left = split.maybeChild(index);
	const right = split.maybeChild(index + 1);
	if (
		!original ||
		!left ||
		!right ||
		original.type !== original.type.schema.nodes.paragraph ||
		!original.sameMarkup(left) ||
		!original.sameMarkup(right) ||
		rightInsertionSize > right.content.size
	) {
		return;
	}
	const retainedRight = right.content.cut(rightInsertionSize);
	const offset = original.content.size - retainedRight.size;
	if (
		offset < 0 ||
		offset > left.content.size ||
		(!allowLeftInsertion && offset !== left.content.size)
	) {
		return;
	}
	const prefix = original.content.cut(0, offset);
	const retainedLeft = left.content.cut(0, offset);
	const suffix = original.content.cut(offset);
	if (!prefix.eq(retainedLeft) || !suffix.eq(retainedRight)) {
		return;
	}
	const othersMatch = joined.children.every((block, i) => {
		return i === index || block.eq(split.child(i < index ? i : i + 1));
	});
	return othersMatch ? offset : undefined;
}

export function matchRevisionCaret(
	endpoint: AuthoredEndpoint,
	before: ReadonlyMap<string, Node>,
	after: ReadonlyMap<string, Node>,
): AuthoredEndpoint | undefined {
	const source = before.get(endpoint.chapter);
	const target = after.get(endpoint.chapter);
	if (source && target && endpoint.block > 0) {
		// Use the caret in the right half before looking for an identical block elsewhere.
		const left = endpoint.block - 1;
		const offset = paragraphSplitOffset(target, source, left, {
			rightInsertionSize: endpoint.offset,
			allowLeftInsertion: true,
		});
		if (offset !== undefined) {
			const right = source.child(endpoint.block);
			if (offset === 0 && right.content.size === 0 && source.child(left).eq(right)) {
				// Do not infer which boundary disappeared inside a run of identical blanks.
				const preceding = left > 0 ? source.child(left - 1) : undefined;
				const following = source.maybeChild(endpoint.block + 1);
				if (preceding?.eq(right) || following?.eq(right)) {
					return;
				}
			}
			return { ...endpoint, block: left, offset, affinity: offset === 0 ? 'after' : 'before' };
		}
	}
	const exact = matchRevisionEndpoint(endpoint, before, after);
	if (exact) {
		return exact;
	}
	const previous = source?.maybeChild(endpoint.block);
	const next = target?.maybeChild(endpoint.block);
	if (
		!source ||
		!target ||
		!previous?.isTextblock ||
		!next?.isTextblock ||
		!previous.sameMarkup(next) ||
		endpoint.offset > previous.content.size ||
		source.childCount !== target.childCount
	) {
		return;
	}
	// Only map a changed block when the rest of the chapter identifies the same slot.
	const otherBlocksMatch = source.children.every(
		(block, index) => index === endpoint.block || block.eq(target.child(index)),
	);
	if (!otherBlocksMatch) {
		return;
	}
	const start = previous.content.findDiffStart(next.content);
	const end = previous.content.findDiffEnd(next.content);
	if (start === null || !end) {
		return;
	}
	// Repeated text can make the common prefix and suffix overlap. Prefer the prefix.
	const sourceEnd = Math.max(start, end.a);
	const targetEnd = Math.max(start, end.b);
	const offset =
		endpoint.offset >= sourceEnd
			? targetEnd + endpoint.offset - sourceEnd
			: Math.min(endpoint.offset, start);
	return { ...endpoint, offset };
}

// Use a surviving authored boundary when an exact correspondence cannot be established.
export function nearestRevisionCaret(
	endpoint: AuthoredEndpoint,
	before: ReadonlyMap<string, Node>,
	after: ReadonlyMap<string, Node>,
): AuthoredEndpoint | undefined {
	const source = before.get(endpoint.chapter);
	const target = after.get(endpoint.chapter);
	if (!source || !target) {
		return;
	}
	const start = source.content.findDiffStart(target.content);
	if (start === null) {
		return endpoint;
	}
	const atBoundary = target.resolve(start);
	const block = atBoundary.index(0);
	const removedCount = source.childCount - target.childCount;
	const survivingSuffix =
		removedCount > 0 &&
		target.children.slice(block).every((node, index) => {
			return node.eq(source.child(block + removedCount + index));
		});
	if (!survivingSuffix && atBoundary.depth === 1 && atBoundary.parent.isTextblock) {
		return { ...endpoint, block, offset: atBoundary.parentOffset, affinity: 'before' };
	}
	for (let distance = 0; distance < target.childCount; distance++) {
		const leftIndex = block - distance - 1;
		const left = leftIndex >= 0 ? target.maybeChild(leftIndex) : undefined;
		if (left?.isTextblock) {
			return { ...endpoint, block: leftIndex, offset: left.content.size, affinity: 'before' };
		}
		const rightIndex = block + distance;
		const right = target.maybeChild(rightIndex);
		if (right?.isTextblock) {
			return { ...endpoint, block: rightIndex, offset: 0, affinity: 'after' };
		}
	}
}
