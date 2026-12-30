import { Fragment, type Node } from 'prosemirror-model';
import { markerSchema } from './layout-marker-model';

export type PasteStage = 'through-break' | 'local';

type StageInput = {
	layout: Node;
	authored: Node;
	firstAffectedPage: number;
	validTo: number;
	caret: number;
	pasteStage?: PasteStage;
};

type StagePlan = { initial: Node; from: number; leading: Fragment; unmounted: Fragment };

function endAtExplicitBreak(authoredPage: Node, caret: number): number {
	let end = authoredPage.content.size;
	authoredPage.forEach((block, offset) => {
		// The authored page is a wrapper, so its content starts at document position 1.
		if (block.type === markerSchema.nodes.pageEnd && offset + 1 > caret) {
			end = Math.min(end, offset + block.nodeSize);
		}
	});
	return end;
}

export function planViewportEditStage({
	layout,
	authored,
	firstAffectedPage,
	validTo,
	caret,
	pasteStage,
}: StageInput): StagePlan {
	let from = Math.min(validTo, Math.max(0, firstAffectedPage - 1));
	// A split block must travel with the measured suffix so its tokens stay paired.
	while (from > 0) {
		const last = layout.child(from - 1).lastChild;
		if (last && !last.attrs.layoutFiller && last.attrs.layoutOut == null) {
			break;
		}
		from--;
	}
	const pages: Node[] = [];
	let retainedBlocks = 0;
	for (let index = 0; index < from; index++) {
		const page = layout.child(index);
		pages.push(page);
		page.forEach((block) => {
			if (!block.attrs.layoutFiller && block.attrs.layoutIn == null) {
				retainedBlocks++;
			}
		});
	}
	const authoredPage = authored.child(0);
	let suffixOffset = 0;
	for (let index = 0; index < retainedBlocks; index++) {
		suffixOffset += authoredPage.child(index).nodeSize;
	}
	const end = pasteStage ? endAtExplicitBreak(authoredPage, caret) : authoredPage.content.size;
	const mounted = authoredPage.content.cut(suffixOffset, end);
	const unmounted = authoredPage.content.cut(end);
	// The paginator starts after the retained prefix and only looks forward.
	const leading = pasteStage === 'local' ? Fragment.fromArray(pages) : Fragment.empty;
	const stageFrom = from - leading.childCount;
	const stagePage = markerSchema.nodes.page.createChecked({ index: stageFrom }, mounted);
	const stagePages = leading.childCount ? [stagePage] : [...pages, stagePage];
	const initial = markerSchema.nodes.doc.createChecked(null, stagePages);
	return { initial, from: stageFrom, leading, unmounted };
}

export function restoreViewportEditStage(stageDoc: Node, { leading, unmounted }: StagePlan): Node {
	let doc = stageDoc;
	if (leading.childCount) {
		// Reuse the retained model nodes and restore absolute indexes on the measured pages.
		const measuredPages: Node[] = [];
		stageDoc.forEach((page, _offset, index) => {
			const attrs = { ...page.attrs, index: leading.childCount + index };
			measuredPages.push(page.type.create(attrs, page.content));
		});
		const content = leading.append(Fragment.fromArray(measuredPages));
		doc = stageDoc.copy(content);
	}
	if (unmounted.childCount === 0) {
		return doc;
	}
	if (doc.lastChild?.lastChild?.type !== markerSchema.nodes.pageEnd) {
		throw new Error('The staged layout lost the explicit break before the unmounted content.');
	}
	const nextPage = markerSchema.nodes.page.createChecked({ index: doc.childCount }, unmounted);
	return doc.copy(doc.content.append(Fragment.from(nextPage)));
}
