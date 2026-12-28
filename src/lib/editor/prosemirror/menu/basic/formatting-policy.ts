import { Mark } from 'prosemirror-model';
import { TextSelection, type EditorState } from 'prosemirror-state';

export const caretTypingCommands = ['bold', 'italic'] as const;

export function caretTypingMark(state: EditorState, name: string) {
	if (name !== 'bold' && name !== 'italic') {
		return undefined;
	}
	const { selection, schema } = state;
	const cursor = selection instanceof TextSelection ? selection.$cursor : null;
	const type = schema.marks[name];
	return cursor && type && cursor.parent.type.allowsMarkType(type) ? type : undefined;
}

export function caretTypingMarks(state: EditorState): readonly Mark[] {
	const { selection, storedMarks } = state;
	const cursor = selection instanceof TextSelection ? selection.$cursor : null;
	return cursor ? (storedMarks ?? cursor.marks()) : Mark.none;
}

export const INDENT_MAX = 8;
export const INDENT_MIN = 0;

export type TextAlignment = 'start' | 'end' | 'left' | 'center' | 'right' | 'justify';

export function clampIndent(value: number): number {
	return Math.min(Math.max(value, INDENT_MIN), INDENT_MAX);
}
