import { Fragment, Slice, type Node } from 'prosemirror-model';
import { TextSelection } from 'prosemirror-state';
import chapter from './authored-save-source-chapter.json';
import { markerSchema } from './layout-marker-model';

export const pasteChapter = JSON.stringify(chapter);
export const pasteHtml =
	'<p style="text-align:left"><strong>Harbor order</strong> stays.</p><p style="text-align:left"><em>Keep the map</em> nearby.</p>';

export function samplePaste(): Slice {
	const { nodes, marks } = markerSchema;
	const first = nodes.paragraph.createChecked({ indent: 0, align: 'left' }, [
		markerSchema.text('Harbor order', [marks.bold.create()]),
		markerSchema.text(' stays.'),
	]);
	const second = nodes.paragraph.createChecked({ indent: 0, align: 'left' }, [
		markerSchema.text('Keep the map', [marks.italic.create()]),
		markerSchema.text(' nearby.'),
	]);
	return new Slice(Fragment.fromArray([first, second]), 1, 1);
}

export function sampleReplacementRange(doc: Node): TextSelection {
	const page = doc.child(0);
	const firstStart = 2 + page.child(0).nodeSize;
	const secondStart = firstStart + page.child(1).nodeSize;
	return TextSelection.create(doc, secondStart + 24, firstStart + 16);
}
