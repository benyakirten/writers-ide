import { invoke } from '@tauri-apps/api/core';
import { decodeAuthoredChapter } from './draft';
import type { DraftSnapshot } from './simulated-writer';

export async function loadDesktopChapter(expectedRevision: number): Promise<DraftSnapshot> {
	const result = await invoke<{ revision: number; document: string }>('project_save_trial_load');
	if (result.revision !== expectedRevision || typeof result.document !== 'string') {
		throw new Error('The saved sample revision is missing or invalid.');
	}
	const doc = decodeAuthoredChapter(result.document);
	return { revision: result.revision, doc };
}
