import { DOMSerializer } from 'prosemirror-model';
import { Decoration, DecorationSet, type EditorView } from 'prosemirror-view';

const linesPerPage = 5;
const maxMeasuredCharacters = 8192;

function firstLineAfterPage(paragraph: HTMLElement): number | undefined {
	const walker = document.createTreeWalker(paragraph, NodeFilter.SHOW_TEXT);
	const range = document.createRange();
	let line = 0;
	let top = -Infinity;
	let offset = 0;
	for (let text = walker.nextNode(); text; text = walker.nextNode()) {
		const value = text.textContent ?? '';
		for (let index = 0; index < value.length; index++) {
			range.setStart(text, index);
			range.setEnd(text, index + 1);
			const box = range.getBoundingClientRect();
			if (box.width === 0 || box.top <= top) {
				continue;
			}
			top = box.top;
			line++;
			if (line > linesPerPage) {
				return offset + index;
			}
		}
		offset += value.length;
	}
	return undefined;
}

function makeGap(): HTMLElement {
	const gap = document.createElement('span');
	gap.dataset.stackedPageGap = '';
	gap.setAttribute('aria-hidden', 'true');
	return gap;
}

// The trial only measures the opening paragraph. Its mirror never receives input.
export function measureStackedParagraph(view: EditorView): DecorationSet {
	const { doc, schema } = view.state;
	const paragraph = doc.firstChild;
	if (
		paragraph?.type !== schema.nodes.paragraph ||
		paragraph.content.size > maxMeasuredCharacters
	) {
		return DecorationSet.empty;
	}
	const measure = DOMSerializer.fromSchema(schema).serializeNode(paragraph);
	if (!(measure instanceof HTMLElement)) {
		return DecorationSet.empty;
	}
	const rendered = view.nodeDOM(0);
	if (!(rendered instanceof HTMLElement)) {
		return DecorationSet.empty;
	}
	const width = rendered.getBoundingClientRect().width;
	if (width === 0) {
		return DecorationSet.empty;
	}
	const style = getComputedStyle(rendered);
	measure.style.position = 'absolute';
	measure.style.left = '0';
	measure.style.top = '0';
	measure.style.width = `${width}px`;
	measure.style.font = style.font;
	measure.style.whiteSpace = style.whiteSpace;
	measure.style.overflowWrap = style.overflowWrap;
	measure.style.margin = '0';
	measure.style.visibility = 'hidden';
	measure.setAttribute('aria-hidden', 'true');
	document.body.append(measure);
	try {
		const offset = firstLineAfterPage(measure);
		if (offset === undefined) {
			return DecorationSet.empty;
		}
		const gap = Decoration.widget(offset + 1, makeGap, { key: 'manuscript-stacked-page-gap' });
		return DecorationSet.create(doc, [gap]);
	} finally {
		measure.remove();
	}
}
