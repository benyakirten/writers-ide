import { invoke } from '@tauri-apps/api/core';
import type { Node } from 'prosemirror-model';
import type { HistoryCaret } from './paged-chapter-endpoints';

export type Chapter = Readonly<{ id: string; title: string }>;
export type ProjectOutline = Readonly<{
	commit: string;
	publishedCommit?: string;
	title: string;
	chapters: readonly Chapter[];
}>;
export type ChapterDraft = Readonly<{ doc: Node; saved: Node | null }>;
export type SaveCapture = Readonly<{
	attempt: string;
	baseCommit: string;
	chapters: readonly Chapter[];
	bodies: ReadonlyMap<string, Node>;
	retiredChapterIds: readonly string[];
}>;
export type SaveReceipt = Readonly<{
	commit: string;
	visibleFilesCurrent: boolean;
	indexCurrent: boolean;
}>;

export type HistoryRevision = Readonly<{ commit: string; parent: string | null }>;
export type HistoryDirection = { kind: 'undo' | 'redo' } | { kind: 'visit'; commit: string };
export type HistoryVisit = Readonly<{
	current: ProjectOutline;
	changed: readonly string[];
	bodies: Readonly<Record<string, string>>;
	caret?: Partial<HistoryCaret>;
}>;
export type HistoryPreview = Readonly<{
	revision: ProjectOutline;
	chapter: string | null;
	document: string | null;
}>;

export function sameOutline(left: readonly Chapter[], right: readonly Chapter[]): boolean {
	return (
		left.length === right.length &&
		left.every((chapter, index) => {
			const other = right[index];
			return chapter.id === other.id && chapter.title === other.title;
		})
	);
}

export function bodyIsDirty({ doc, saved }: ChapterDraft): boolean {
	return saved === null || !doc.eq(saved);
}

export function newChapterId(): string {
	const bytes = crypto.getRandomValues(new Uint8Array(16));
	return Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
}

export function createProject(title: string): Promise<ProjectOutline | null> {
	return invoke('local_project_create', { title });
}

export function openProject(): Promise<ProjectOutline | null> {
	return invoke('local_project_open');
}

export function readChapter(id: string): Promise<string> {
	return invoke('local_project_chapter', { id });
}

export function saveProject(capture: SaveCapture): Promise<SaveReceipt> {
	const { attempt, baseCommit, chapters, bodies, retiredChapterIds } = capture;
	const edits = Array.from(bodies, ([id, doc]) => ({ id, document: JSON.stringify(doc.toJSON()) }));
	const retirements = retiredChapterIds.length ? { retiredChapterIds } : {};
	return invoke('local_project_save', { attempt, baseCommit, chapters, edits, ...retirements });
}

export function recordProjectHistory(
	capture: Omit<SaveCapture, 'attempt'>,
	caret?: HistoryCaret,
): Promise<HistoryRevision> {
	const { baseCommit, chapters, bodies, retiredChapterIds } = capture;
	const edits = Array.from(bodies, ([id, doc]) => ({ id, document: JSON.stringify(doc.toJSON()) }));
	return invoke('local_project_record_history', {
		baseCommit,
		chapters,
		edits,
		retiredChapterIds,
		...(caret && { caret }),
	});
}

export function moveProjectHistory(
	baseCommit: string,
	direction: HistoryDirection,
	loaded: readonly string[],
): Promise<HistoryVisit | null> {
	return invoke('local_project_move_history', { baseCommit, direction, loaded });
}

export function previewProjectHistory(
	commit: string,
	preferredChapter?: string,
): Promise<HistoryPreview> {
	return invoke('local_project_preview_history', { commit, preferredChapter });
}

export function readProjectHistory(): Promise<HistoryRevision[]> {
	return invoke('local_project_history_revisions');
}

export function readFileUpdateInterval(): Promise<number | null> {
	return invoke('local_project_file_update_interval');
}

export function setFileUpdateInterval(seconds: number | null): Promise<void> {
	return invoke('local_project_set_file_update_interval', { seconds });
}

export function saveProjectHistory(
	capture: SaveCapture,
	currentCommit: string,
): Promise<SaveReceipt> {
	const { attempt, baseCommit } = capture;
	return invoke('local_project_save_history', { attempt, baseCommit, currentCommit });
}

export function checkProjectSave({
	attempt,
	baseCommit,
}: SaveCapture): Promise<SaveReceipt | null> {
	return invoke('local_project_check_save', { attempt, baseCommit });
}

export function copySavedProject(): Promise<boolean> {
	return invoke('local_project_copy_saved');
}

export function closeProject(): Promise<void> {
	return invoke('local_project_close');
}

export function finishExit(): Promise<void> {
	return invoke('local_project_finish_exit');
}
