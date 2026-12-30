import type { Node, Slice } from 'prosemirror-model';
import { EditorState, TextSelection, type Transaction } from 'prosemirror-state';
import { encodeMarkedContent, markerSchema } from './layout-marker-model';

export type AuthoredSelection = Readonly<{ anchor: number; head: number }>;
export type ProjectNote = Readonly<{ id: string; text: string }>;

type ProjectSnapshot = Readonly<{
	doc: Node;
	notes: readonly ProjectNote[];
	selection: AuthoredSelection;
}>;

type HistoryEntry = { before: ProjectSnapshot; after: ProjectSnapshot };
type ReplacementOptions = { adjacentParagraphs?: true; note?: ProjectNote };

type TextFragment = {
	blockIndex: number;
	pageIndex: number;
	layoutStart: number;
	authoredStart: number;
	size: number;
	node: Node;
};

function encodeBootstrap(doc: Node): string {
	const page = doc.firstChild;
	if (doc.childCount !== 1 || page?.type !== markerSchema.nodes.page) {
		throw new Error('Expected one authored bootstrap page');
	}
	const encoded = encodeMarkedContent(doc);
	// The codec already refuses split markers or peers on a single page. Unlike layout, the
	// authored page must not contain filler, even when the codec could omit it.
	for (let index = 0; index < page.childCount; index++) {
		if (page.child(index).attrs.layoutFiller === true) {
			throw new Error('Unexpected filler in the authored bootstrap page');
		}
	}
	return encoded;
}

function mapTextFragments(layout: Node, authored: Node): TextFragment[] {
	const encodedAuthored = encodeBootstrap(authored);
	const encodedLayout = encodeMarkedContent(layout);
	if (encodedLayout !== encodedAuthored) {
		throw new Error('Layout content does not match the authored document');
	}

	const blockStarts: number[] = [];
	authored.child(0).forEach((_block, offset) => {
		blockStarts.push(offset + 2);
	});

	const fragments: TextFragment[] = [];
	let blockIndex = -1;
	let inlineOffset = 0;
	function visitPage(page: Node, pageOffset: number, pageIndex: number): void {
		function visitBlock(block: Node, blockOffset: number): void {
			if (block.attrs.layoutFiller === true) {
				return;
			}
			// The codec verified the pair before we rely on the incoming token.
			if (block.attrs.layoutIn == null) {
				blockIndex++;
				inlineOffset = 0;
			}
			if (block.isTextblock) {
				const size = block.content.size;
				fragments.push({
					blockIndex,
					pageIndex,
					layoutStart: pageOffset + blockOffset + 2,
					authoredStart: blockStarts[blockIndex] + inlineOffset,
					size,
					node: block,
				});
				inlineOffset += size;
			}
		}
		page.forEach(visitBlock);
	}
	layout.forEach(visitPage);
	return fragments;
}

function locateLayoutEndpoint(fragments: TextFragment[], pos: number): TextFragment {
	const fragment = fragments.find(({ layoutStart, size }) => {
		return pos >= layoutStart && pos <= layoutStart + size;
	});
	if (!Number.isInteger(pos) || fragment?.node.type !== markerSchema.nodes.paragraph) {
		throw new RangeError('Expected a position in a direct non-filler layout paragraph');
	}
	return fragment;
}

export function projectSelectionToLayout(
	layout: Node,
	authored: Node,
	selection: AuthoredSelection,
): AuthoredSelection {
	const fragments = mapTextFragments(layout, authored);
	function project(pos: number, side: 'left' | 'right'): number {
		const contains = ({ authoredStart, size }: TextFragment) => {
			return pos >= authoredStart && pos <= authoredStart + size;
		};
		const fragment = side === 'left' ? fragments.find(contains) : fragments.findLast(contains);
		if (!Number.isInteger(pos) || !fragment) {
			throw new RangeError('Expected a position in a direct authored text block');
		}
		return fragment.layoutStart + (pos - fragment.authoredStart);
	}

	// At a split, use the side inside the selected range. A caret uses the right fragment.
	const { anchor, head } = selection;
	return {
		anchor: project(anchor, anchor > head ? 'left' : 'right'),
		head: project(head, head > anchor ? 'left' : 'right'),
	};
}

function snapshot(
	doc: Node,
	notes: readonly ProjectNote[],
	{ anchor, head }: AuthoredSelection,
): ProjectSnapshot {
	return Object.freeze({ doc, notes, selection: Object.freeze({ anchor, head }) });
}

export class AuthoredProjectHistory {
	#current: ProjectSnapshot;
	#undo: HistoryEntry[] = [];
	#redo: HistoryEntry[] = [];

	constructor(doc: Node, initialNotes: readonly ProjectNote[] = []) {
		encodeBootstrap(doc);
		const { selection } = EditorState.create({ doc });
		this.#current = snapshot(doc, Object.freeze([]), selection);
		for (const note of initialNotes) {
			const notes = this.#withNote(note);
			this.#current = snapshot(doc, notes, selection);
		}
	}

	get current(): ProjectSnapshot {
		return this.#current;
	}

	get undoDepth(): number {
		return this.#undo.length;
	}

	get redoDepth(): number {
		return this.#redo.length;
	}

	replaceText(layout: Node, selection: AuthoredSelection, text: string): void {
		this.#replace(layout, selection, text);
	}

	replaceAcrossAdjacentParagraphs(layout: Node, selection: AuthoredSelection, text: string): void {
		this.#replace(layout, selection, text, { adjacentParagraphs: true });
	}

	pasteAcrossAdjacentParagraphs(layout: Node, selection: AuthoredSelection, slice: Slice): void {
		const { state, transaction } = prepareAdjacentParagraphPaste(
			this.#current.doc,
			layout,
			selection,
			slice,
		);
		this.#recordReplacement(state, transaction, this.#current.notes);
	}

	replaceAndAddNote(
		layout: Node,
		selection: AuthoredSelection,
		text: string,
		note: ProjectNote,
	): void {
		this.#replace(layout, selection, text, { note });
	}

	addNote(note: ProjectNote): void {
		const before = this.#current;
		const notes = this.#withNote(note);
		const after = snapshot(before.doc, notes, before.selection);
		this.#record(before, after);
	}

	editNote(id: string, text: string): boolean {
		const before = this.#current;
		const note = before.notes.find((note) => note.id === id);
		if (!note || typeof text !== 'string') {
			throw new RangeError('Expected an existing project note and text');
		}
		if (note.text === text) {
			return false;
		}
		const notes = before.notes.map((entry) =>
			entry === note ? Object.freeze({ id, text }) : entry,
		);
		const after = snapshot(before.doc, Object.freeze(notes), before.selection);
		this.#record(before, after);
		return true;
	}

	undo(): boolean {
		const entry = this.#undo.pop();
		if (!entry) {
			return false;
		}
		this.#redo.push(entry);
		this.#current = entry.before;
		return true;
	}

	redo(): boolean {
		const entry = this.#redo.pop();
		if (!entry) {
			return false;
		}
		this.#undo.push(entry);
		this.#current = entry.after;
		return true;
	}

	#replace(
		layout: Node,
		selection: AuthoredSelection,
		text: string,
		options: ReplacementOptions = {},
	): void {
		const { notes } = this.#current;
		const { note, adjacentParagraphs } = options;
		const nextNotes = note ? this.#withNote(note) : notes;
		if (text.length === 0) {
			throw new RangeError('Expected nonempty replacement text');
		}
		const state = replacementState(this.#current.doc, layout, selection, adjacentParagraphs);
		const tr = state.tr.insertText(text);
		if (note) {
			const link = markerSchema.marks.link.create({ href: `#${note.id}` });
			tr.addMark(state.selection.from, tr.selection.head, link);
		}
		this.#recordReplacement(state, tr, nextNotes);
	}

	#recordReplacement(state: EditorState, tr: Transaction, nextNotes: readonly ProjectNote[]): void {
		tr.doc.check();
		const before = snapshot(state.doc, this.#current.notes, state.selection);
		const after = snapshot(tr.doc, nextNotes, tr.selection);
		this.#record(before, after);
	}

	#withNote({ id, text }: ProjectNote): readonly ProjectNote[] {
		if (!/^[a-zA-Z0-9_-]+$/.test(id)) {
			throw new RangeError('Expected a simple project note ID');
		}
		const { notes } = this.#current;
		if (notes.some((note) => note.id === id)) {
			throw new Error(`Duplicate project note ID: ${id}`);
		}
		const note = Object.freeze({ id, text });
		return Object.freeze([...notes, note]);
	}

	#record(before: ProjectSnapshot, after: ProjectSnapshot): void {
		this.#undo.push({ before, after });
		this.#redo.length = 0;
		this.#current = after;
	}
}

function replacementState(
	doc: Node,
	layout: Node,
	selection: AuthoredSelection,
	adjacentParagraphs = false,
): EditorState {
	const fragments = mapTextFragments(layout, doc);
	const anchor = locateLayoutEndpoint(fragments, selection.anchor);
	const head = locateLayoutEndpoint(fragments, selection.head);
	const blockDistance = Math.abs(anchor.blockIndex - head.blockIndex);
	const expectedDistance = adjacentParagraphs ? 1 : 0;
	if (anchor.pageIndex === head.pageIndex || blockDistance !== expectedDistance) {
		throw new RangeError(
			adjacentParagraphs
				? 'Expected a selection across pages in two adjacent logical paragraphs'
				: 'Expected a selection across pages in one logical paragraph',
		);
	}
	const anchorPos = anchor.authoredStart + (selection.anchor - anchor.layoutStart);
	const headPos = head.authoredStart + (selection.head - head.layoutStart);
	if (anchorPos === headPos) {
		throw new RangeError('The layout selection contains no authored content');
	}
	const authoredSelection = TextSelection.create(doc, anchorPos, headPos);
	return EditorState.create({ doc, selection: authoredSelection });
}

type ChapterEdit = { kind: 'replace'; text: string } | { kind: 'delete'; direction: -1 | 1 };

function hasChapterDivider(doc: Node, from: number, to: number): boolean {
	let found = false;
	doc.nodesBetween(from, to, (node) => {
		if (node.type === markerSchema.nodes.chapterBoundary) {
			found = true;
		}
		return !found;
	});
	return found;
}

export function prepareChapterBoundaryEdit(
	authored: Node,
	layout: Node,
	selection: TextSelection,
	edit: ChapterEdit,
): { transaction: Transaction; retiredId: string } | undefined {
	if (
		selection.empty
			? edit.kind !== 'delete'
			: !hasChapterDivider(layout, selection.from, selection.to)
	) {
		return;
	}
	const fragments = mapTextFragments(layout, authored);
	function project(pos: number): number | undefined {
		const fragment = fragments.find(
			({ layoutStart, size }) => pos >= layoutStart && pos <= layoutStart + size,
		);
		return fragment && fragment.authoredStart + pos - fragment.layoutStart;
	}
	const anchor = project(selection.anchor);
	const head = project(selection.head);
	if (anchor === undefined || head === undefined) {
		return;
	}
	const authoredSelection = TextSelection.create(authored, anchor, head);
	const state = EditorState.create({ doc: authored, selection: authoredSelection });
	if (edit.kind === 'delete' && authoredSelection.empty) {
		const { $head } = authoredSelection;
		const backward = edit.direction < 0;
		const end = backward ? 0 : $head.parent.content.size;
		if ($head.parentOffset !== end) {
			return;
		}
		const edge = authored.resolve(backward ? $head.before() : $head.after());
		const divider = backward ? edge.nodeBefore : edge.nodeAfter;
		if (divider?.type !== markerSchema.nodes.chapterBoundary) {
			return;
		}
		const from = backward ? edge.pos - divider.nodeSize : edge.pos;
		return {
			transaction: state.tr.delete(from, from + divider.nodeSize),
			retiredId: divider.attrs.nextId,
		};
	}
	const dividers: Node[] = [];
	authored.nodesBetween(authoredSelection.from, authoredSelection.to, (node) => {
		if (node.type === markerSchema.nodes.chapterBoundary) {
			dividers.push(node);
		}
	});
	if (
		dividers.length !== 1 ||
		authoredSelection.$from.parent.type !== markerSchema.nodes.paragraph ||
		authoredSelection.$to.parent.type !== markerSchema.nodes.paragraph
	) {
		throw new Error('Select text in two paragraphs across one chapter divider.');
	}
	const transaction =
		edit.kind === 'replace' ? state.tr.insertText(edit.text) : state.tr.deleteSelection();
	return { transaction, retiredId: dividers[0].attrs.nextId };
}

export function projectLayoutParagraphSelection(
	authored: Node,
	layout: Node,
	selection: TextSelection,
): TextSelection {
	const fragments = mapTextFragments(layout, authored);
	function project(pos: number): number {
		const fragment = locateLayoutEndpoint(fragments, pos);
		return fragment.authoredStart + pos - fragment.layoutStart;
	}
	return TextSelection.create(authored, project(selection.anchor), project(selection.head));
}

const graphemes = new Intl.Segmenter(undefined, { granularity: 'grapheme' });

export function prepareParagraphDeletion(
	authored: Node,
	layout: Node,
	selection: TextSelection,
	direction: -1 | 1,
): Transaction | undefined {
	const { $from, $to } = selection;
	const paragraphType = markerSchema.nodes.paragraph;
	if (
		$from.parent.type !== paragraphType ||
		$to.parent.type !== paragraphType ||
		$from.parent.attrs.layoutFiller ||
		$to.parent.attrs.layoutFiller
	) {
		return;
	}
	const projected = projectLayoutParagraphSelection(authored, layout, selection);
	if (!projected.$from.sameParent(projected.$to) || (!selection.empty && projected.empty)) {
		return;
	}
	const { $head } = projected;
	let hasInlineObject = false;
	$head.parent.forEach((child) => {
		if (!child.isText) {
			hasInlineObject = true;
		}
	});
	if (hasInlineObject) {
		return;
	}
	const state = EditorState.create({ doc: authored, selection: projected });
	if (!projected.empty) {
		return state.tr.deleteSelection();
	}
	const offset = $head.parentOffset + (direction < 0 ? -1 : 0);
	const segment = graphemes.segment($head.parent.textContent).containing(offset);
	if (!segment) {
		return;
	}
	const from = $head.start() + segment.index;
	return state.tr.delete(from, from + segment.segment.length);
}

export function manuscriptClipboardState(
	authored: Node,
	layout: Node,
	selection: TextSelection,
): EditorState {
	const projected = projectLayoutParagraphSelection(authored, layout, selection);
	if (!selection.empty && projected.empty) {
		throw new Error('The selection contains only page layout.');
	}
	return EditorState.create({ doc: authored, selection: projected });
}

export function manuscriptClipboardRetirement(state: EditorState): string | undefined {
	const { from, to } = state.selection;
	const retired: string[] = [];
	state.doc.nodesBetween(from, to, (node) => {
		if (node.type === markerSchema.nodes.chapterBoundary) {
			retired.push(node.attrs.nextId);
		}
	});
	if (retired.length > 1) {
		throw new Error('Cut or paste across only one chapter divider at a time.');
	}
	return retired[0];
}

export function prepareAdjacentParagraphPaste(
	doc: Node,
	layout: Node,
	selection: AuthoredSelection,
	slice: Slice,
) {
	if (slice.openStart !== 1 || slice.openEnd !== 1 || slice.content.childCount !== 2) {
		throw new RangeError('Expected a paste slice with two open paragraphs');
	}
	slice.content.forEach((block) => {
		const { layoutIn, layoutOut, layoutFiller, peer } = block.attrs;
		if (
			block.type !== markerSchema.nodes.paragraph ||
			layoutIn != null ||
			layoutOut != null ||
			layoutFiller ||
			peer
		) {
			throw new RangeError('Expected authored paragraphs without layout markers');
		}
	});
	const state = replacementState(doc, layout, selection, true);
	const transaction = state.tr.replaceSelection(slice);
	return { state, transaction };
}
