import { Fragment } from 'prosemirror-model';
import {
	decodeMarkedContent,
	encodeMarkedContent,
	markerSchema,
} from '../../../e2e/fixtures/word-processing/layout-marker-model';
import { checkNoteLink, isShareId, NOTE_ID, type AuthoredState } from './project-session-history';
import { MAX_PAYLOAD_BYTES } from './protocol';

export const SHARED_CHAPTER_ID = 'chapter';
export const MAX_SHARE_BYTES = 2 * MAX_PAYLOAD_BYTES;
const encoder = new TextEncoder();

type ShareIdentity = Readonly<{ projectId: string; baseId: string }>;
type ShareContent = Pick<AuthoredState, 'doc' | 'notes'>;

export async function readShareFile(file: Blob): Promise<string> {
	if (file.size > MAX_SHARE_BYTES) {
		throw new Error('Share copy exceeds the fixture size limit');
	}
	const bytes = await file.arrayBuffer();
	return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
}

function checkBytes(text: string, limit: number): void {
	if (text.length > limit || encoder.encode(text).length > limit) {
		throw new Error('Share copy exceeds the fixture size limit');
	}
}

export function createShareCopy(
	{ projectId, baseId }: ShareIdentity,
	{ doc, notes }: ShareContent,
): string {
	const chapter = encodeMarkedContent(doc);
	const note = notes[0] ?? null;
	checkBytes(chapter, MAX_PAYLOAD_BYTES);
	checkBytes(JSON.stringify(note), MAX_PAYLOAD_BYTES);
	const text = JSON.stringify({
		version: 1,
		projectId,
		baseId,
		chapterId: SHARED_CHAPTER_ID,
		chapter,
		note,
	});
	checkBytes(text, MAX_SHARE_BYTES);
	return text;
}

export function openShareCopy(text: string): ShareIdentity & ShareContent {
	checkBytes(text, MAX_SHARE_BYTES);
	const value = JSON.parse(text) as Partial<
		Record<'version' | 'projectId' | 'baseId' | 'chapterId' | 'chapter' | 'note', unknown>
	> | null;
	if (
		value?.version !== 1 ||
		Object.keys(value).length !== 6 ||
		value.chapterId !== SHARED_CHAPTER_ID ||
		!isShareId(value.projectId) ||
		!isShareId(value.baseId) ||
		typeof value.chapter !== 'string'
	) {
		throw new Error('Invalid Chapter Five share copy');
	}
	const note = readShareNote(value.note);
	checkBytes(JSON.stringify(note), MAX_PAYLOAD_BYTES);
	checkBytes(value.chapter, MAX_PAYLOAD_BYTES);
	const doc = decodeMarkedContent(value.chapter);
	checkNoteLink(doc, note !== null);
	doc.descendants((node) => {
		const link = markerSchema.marks.link.isInSet(node.marks);
		if (link && link.attrs.href !== `#${NOTE_ID}`) {
			throw new Error('The fixture share copy only supports links to its research note');
		}
	});
	const notes = Object.freeze(note === null ? [] : [note]);
	return Object.freeze({ projectId: value.projectId, baseId: value.baseId, doc, notes });
}

function readShareNote(note: unknown) {
	if (note === null) {
		return null;
	}
	if (
		!note ||
		typeof note !== 'object' ||
		Object.keys(note).length !== 2 ||
		!('id' in note) ||
		note.id !== NOTE_ID ||
		!('text' in note) ||
		typeof note.text !== 'string'
	) {
		throw new Error('Invalid share copy note');
	}
	return Object.freeze({ id: NOTE_ID, text: note.text });
}

export function appendShareParagraph(text: string, paragraph: string): string {
	const content = openShareCopy(text);
	const trimmed = paragraph.trim();
	if (!trimmed || /[\r\n]/.test(trimmed)) {
		throw new Error('Enter one nonempty paragraph');
	}
	checkBytes(trimmed, MAX_PAYLOAD_BYTES);
	const { doc } = content;
	const page = doc.child(0);
	const block = markerSchema.nodes.paragraph.createChecked(null, markerSchema.text(trimmed));
	const children = page.content.append(Fragment.from(block));
	const updated = page.copy(children);
	return createShareCopy(content, {
		doc: doc.copy(doc.content.replaceChild(0, updated)),
		notes: content.notes,
	});
}
