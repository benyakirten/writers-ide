import { invoke } from '@tauri-apps/api/core';
import type { Node } from 'prosemirror-model';
import { decodeOrder, encodeProject, type DesktopProjectSnapshot } from './desktop-project';
import { decodeAuthoredChapter } from './draft';
import type { ChapterOrder } from './sample';

type Difference = { path: string; kind: 'changed' | 'missing' | 'not-a-file' };
type Recovery = { locks: Array<'branch' | 'index'> };
type StoredInspection = {
	commit: string;
	outline: string;
	chapterFive: string;
	chapterSix: string;
	differences: readonly Difference[];
	recovery?: Recovery;
};

export type GitInspection = Readonly<{
	commit: string;
	order: ChapterOrder;
	doc: Node;
	chapterSix: Node;
	differences: readonly Difference[];
	recovery?: Recovery;
}>;
export type GitInspectionTabData = { gitInspection: GitInspection };

export async function openGitSample(): Promise<GitInspection | null> {
	const report = await invoke<StoredInspection | null>('project_save_trial_git_open');
	return report === null ? null : decodeGitInspection(report);
}

export async function enableGitCatalogEditing(): Promise<GitInspection> {
	const report = await invoke<StoredInspection>('project_save_trial_git_catalog_enable_editing');
	return decodeGitInspection(report);
}

function decodeGitInspection(report: StoredInspection): GitInspection {
	const order = decodeOrder(report.outline);
	const doc = decodeAuthoredChapter(report.chapterFive);
	const chapterSix = decodeAuthoredChapter(report.chapterSix);
	const { commit, differences, recovery } = report;
	return { commit, order, doc, chapterSix, differences, ...(recovery && { recovery }) };
}

export type GitSaveReceipt = {
	commit: string;
	visibleFilesCurrent: boolean;
	indexCurrent: boolean;
};

export function saveGitSample(
	attempt: string,
	baseCommit: string,
	snapshot: DesktopProjectSnapshot,
): Promise<GitSaveReceipt> {
	return invoke('project_save_trial_git_save', { attempt, baseCommit, ...encodeProject(snapshot) });
}

export function checkGitSampleSave(
	attempt: string,
	baseCommit: string,
): Promise<GitSaveReceipt | null> {
	return invoke('project_save_trial_git_check_save', { attempt, baseCommit });
}

export function copySavedRevision(): Promise<boolean> {
	return invoke('project_save_trial_git_copy');
}

export function recoverEditableProject(): Promise<boolean> {
	return invoke('project_save_trial_git_recover');
}

export function createEditableCopyWithoutHistory(): Promise<boolean> {
	return invoke('project_save_trial_git_copy_without_history');
}
