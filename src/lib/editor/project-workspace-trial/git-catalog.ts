import { invoke } from '@tauri-apps/api/core';
import type { Node } from 'prosemirror-model';
import { decodeOrder } from './desktop-project';
import { decodeAuthoredChapter } from './draft';
import type { ChapterId, ChapterOrder } from './sample';

type StoredCatalog = { commit: string; outline: string; readMs: number };
type StoredChapter = { document: string; readMs: number };
export type GitCatalog = { commit: string; order: ChapterOrder; readMs: number };
export type GitCatalogTabData = { catalog: GitCatalog };
export type GitCatalogVerification = {
	commit: string;
	elapsedMs: number;
	outcome:
		| { status: 'verified' }
		| {
				status: 'differences-found';
				files: readonly { path: string; kind: 'changed' | 'missing' | 'not-a-file' }[];
				indexMatches: boolean;
		  }
		| { status: 'check-interrupted'; reason: string };
};

export function verifyGitCatalog(): Promise<GitCatalogVerification> {
	return invoke('project_save_trial_git_catalog_verify');
}

export async function openGitCatalog(): Promise<GitCatalog | null> {
	const report = await invoke<StoredCatalog | null>('project_save_trial_git_catalog_open');
	if (report === null) {
		return null;
	}
	const order = decodeOrder(report.outline);
	return { commit: report.commit, order, readMs: report.readMs };
}

export async function readGitCatalogChapter(
	chapter: ChapterId,
): Promise<{ doc: Node; readMs: number }> {
	const report = await invoke<StoredChapter>('project_save_trial_git_catalog_chapter', { chapter });
	const doc = decodeAuthoredChapter(report.document);
	return { doc, readMs: report.readMs };
}
