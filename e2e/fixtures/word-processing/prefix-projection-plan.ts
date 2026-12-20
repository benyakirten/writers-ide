import { Fragment, type Node } from 'prosemirror-model';
import { encodeMarkedContent, markerSchema } from './layout-marker-model';

const { page, pageEnd } = markerSchema.nodes;

function authoredPage(doc: Node): Node | null {
	const onlyPage = doc.firstChild;
	if (doc.childCount !== 1 || onlyPage?.type !== page) {
		return null;
	}
	// The codec rejects split markers and peers on a single page, but can omit untouched filler.
	const hasFiller = onlyPage.content.content.some((block) => block.attrs.layoutFiller === true);
	return hasFiller ? null : onlyPage;
}

function firstBreak(blocks: readonly Node[]): number {
	return blocks.findIndex((block) => block.type === pageEnd);
}

function sameSuffix(
	previous: readonly Node[],
	previousBreak: number,
	next: readonly Node[],
	nextBreak: number,
): boolean {
	const length = previous.length - previousBreak - 1;
	if (length !== next.length - nextBreak - 1) {
		return false;
	}
	for (let offset = 1; offset <= length; offset++) {
		if (!previous[previousBreak + offset].eq(next[nextBreak + offset])) {
			return false;
		}
	}
	return true;
}

export function planPrefixReuse(
	previousAuthored: Node,
	nextAuthored: Node,
	previousLayout: Node,
	previousWidth: number,
	nextWidth: number,
): { end: number; page: Node; suffixPages: number } | null {
	if (!Number.isFinite(previousWidth) || previousWidth <= 0 || previousWidth !== nextWidth) {
		return null;
	}

	const previousPage = authoredPage(previousAuthored);
	const nextPage = authoredPage(nextAuthored);
	if (!previousPage || !nextPage) {
		return null;
	}

	try {
		const previousContent = encodeMarkedContent(previousAuthored);
		const layoutContent = encodeMarkedContent(previousLayout);
		if (layoutContent !== previousContent) {
			return null;
		}
		encodeMarkedContent(nextAuthored);
	} catch {
		return null;
	}

	const previousBlocks = previousPage.content.content;
	const nextBlocks = nextPage.content.content;
	const previousBreak = firstBreak(previousBlocks);
	const nextBreak = firstBreak(nextBlocks);
	if (previousBreak < 0 || nextBreak < 0) {
		return null;
	}
	if (!sameSuffix(previousBlocks, previousBreak, nextBlocks, nextBreak)) {
		return null;
	}

	let end = 0;
	for (let index = 0; index < previousLayout.childCount; index++) {
		const oldPage = previousLayout.child(index);
		end += oldPage.nodeSize;
		const oldBreak = firstBreak(oldPage.content.content);
		if (oldBreak < 0) {
			continue;
		}
		const suffixPages = previousLayout.childCount - index - 1;
		if (oldBreak !== oldPage.childCount - 1 || suffixPages === 0) {
			return null;
		}

		const prefix = nextBlocks.slice(0, nextBreak + 1);
		const content = Fragment.fromArray(prefix);
		return { end, page: nextPage.copy(content), suffixPages };
	}
	return null;
}
