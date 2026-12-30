import type { EditorView } from 'prosemirror-view';
import { Decoration, DecorationSet } from 'prosemirror-view';

const pageBodyHeight = 72;
const pageGap = 32;

// This fixture measures whole top-level blocks. Decorations change their spacing without
// moving content between DOM parents or introducing page nodes into the editable document.
export function measureManuscriptPages(view: EditorView): DecorationSet {
	const { doc } = view.state;
	const starts: Decoration[] = [];
	let usedHeight = 0;
	let explicitBreak = false;
	doc.forEach((block, from) => {
		const element = view.nodeDOM(from);
		if (!(element instanceof HTMLElement)) {
			throw new Error('Expected a rendered manuscript block');
		}
		const height = element.getBoundingClientRect().height;
		const isBreak = block.type.name === 'pageEnd';
		const overflows = usedHeight > 0 && usedHeight + height > pageBodyHeight;
		if (explicitBreak || (!isBreak && overflows)) {
			const remaining = Math.max(0, pageBodyHeight - usedHeight);
			starts.push(
				Decoration.node(from, from + block.nodeSize, {
					'data-page-start': explicitBreak ? 'explicit' : 'automatic',
					style: `--fixture-page-offset: ${remaining + pageGap}px`,
				}),
			);
			usedHeight = 0;
		}
		usedHeight += height;
		explicitBreak = isBreak;
	});
	return DecorationSet.create(doc, starts);
}
