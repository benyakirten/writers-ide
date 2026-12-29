import type { Node, Slice } from 'prosemirror-model';
import { EditorState, TextSelection } from 'prosemirror-state';
import {
	pagedChapterAt,
	preparePagedChapterCut,
	preparePagedChapterPaste,
	preparePagedChapterTextReplacement,
	readPagedManuscript,
} from '$lib/editor/local-project/paged-chapter-model';

export type RangeEdit =
	| { kind: 'Cut' }
	| { kind: 'Replace'; text: string }
	| { kind: 'Paste'; slice: Slice };

export function editMountedPageRange(
	doc: Node,
	ids: readonly string[],
	anchor: number,
	head: number,
	edit: RangeEdit,
) {
	// The selected end can be in a chapter whose first page is not mounted.
	// Run the same authored checks on the complete backing document.
	const selection = TextSelection.create(doc, anchor, head);
	if (selection.empty) {
		return;
	}
	const left = pagedChapterAt(selection.$from, ids[0]);
	const right = pagedChapterAt(selection.$to, ids[0]);
	const leftIndex = ids.indexOf(left);
	const rightIndex = ids.indexOf(right);
	if (leftIndex < 0 || rightIndex <= leftIndex) {
		return;
	}
	const bodies = readPagedManuscript(doc, ids);
	const before = { first: bodies.get(left)!, next: bodies.get(right)! };
	const nextIds = [...ids.slice(0, leftIndex + 1), ...ids.slice(rightIndex + 1)];
	const unrelated = nextIds.filter((id) => id !== left);
	function readReplacement(candidate: Node): Node {
		const next = readPagedManuscript(candidate, nextIds);
		for (const id of unrelated) {
			const body = next.get(id);
			if (!body || !bodies.get(id)?.eq(body)) {
				throw new Error('The edit changed an unrelated chapter.');
			}
		}
		return next.get(left)!;
	}
	const { tr } = EditorState.create({ doc, selection });
	const cut =
		edit.kind === 'Cut' ? preparePagedChapterCut(tr, right, before, readReplacement) : undefined;
	const result =
		edit.kind === 'Cut'
			? cut
			: edit.kind === 'Replace'
				? preparePagedChapterTextReplacement(tr, right, before, edit.text, false, readReplacement)
				: preparePagedChapterPaste(tr, right, before, edit.slice, readReplacement);
	if (!result) {
		return;
	}
	return {
		transaction: result.transaction,
		ids: nextIds,
		survivor: left,
		body: result.expected,
		clipboard: cut?.slice,
	};
}
