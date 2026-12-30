import type { SvelteFrontendEntry } from '@writers-ide/plugins/svelte';
import { setBlockType } from 'prosemirror-commands';
import { closeHistory } from 'prosemirror-history';
import type { EditorView } from 'prosemirror-view';
import { insertPageBreak } from '../document';
import InsertElements from './InsertElements.svelte';
import { ProjectPresentationSlot } from '../presentation-slot.svelte';

export type ElementAction = 'paragraph' | 'heading' | 'page-break';
export type InsertElementsProps = {
	locked: boolean;
	onAction: (action: ElementAction) => void;
};

export class InsertElementsSlot extends ProjectPresentationSlot<InsertElementsProps> {}

export function createInsertElementsFrontendEntry(slot: InsertElementsSlot): SvelteFrontendEntry {
	return {
		activate(context) {
			context.own(slot.register(InsertElements));
		},
	};
}

export function applyElementAction(view: EditorView, action: ElementAction): void {
	const { state } = view;
	const { paragraph, heading } = state.schema.nodes;
	const command =
		action === 'page-break'
			? insertPageBreak
			: action === 'heading'
				? setBlockType(heading, { level: 2 })
				: setBlockType(paragraph);
	view.focus();
	const applied = command(state, (tr) => view.dispatch(closeHistory(tr)), view);
	if (applied) {
		view.dispatch(closeHistory(view.state.tr));
	}
}
