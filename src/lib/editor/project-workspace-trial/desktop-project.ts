import { invoke } from '@tauri-apps/api/core';
import type { Node } from 'prosemirror-model';
import { createSampleChapterSix, createSampleDraft, decodeAuthoredChapter } from './draft';
import { movedOrder, originalOrder, type ChapterOrder } from './sample';
import type { DraftSnapshot } from './simulated-writer';

export type DesktopProjectSnapshot = DraftSnapshot &
	Readonly<{ order: ChapterOrder; chapterSix: Node }>;
export type ManualProjectTabData = { manualSnapshot: DesktopProjectSnapshot };

export const writerBusyMessage = 'Project is already open for editing.';

export function reportBusyRefusal(): Promise<void> {
	return invoke('project_save_trial_checkpoint', { stage: 'writer-busy' });
}

type StoredProject = {
	revision: number;
	outline: string;
	chapterFive: string;
	chapterSix: string;
};

export function decodeOrder(json: string): ChapterOrder {
	const order: unknown = JSON.parse(json);
	if (Array.isArray(order) && order.length === 2) {
		for (const candidate of [originalOrder, movedOrder]) {
			if (order[0] === candidate[0] && order[1] === candidate[1]) {
				return candidate;
			}
		}
	}
	throw new Error('The saved sample outline is invalid.');
}

function decodeProject(result: StoredProject): DesktopProjectSnapshot {
	if (!Number.isInteger(result.revision) || result.revision < 0 || result.revision > 0xffffffff) {
		throw new Error('The saved project revision is missing or invalid.');
	}
	const order = decodeOrder(result.outline);
	const doc = decodeAuthoredChapter(result.chapterFive);
	const chapterSix = decodeAuthoredChapter(result.chapterSix);
	return { revision: result.revision, order, doc, chapterSix };
}

export async function loadDesktopProject(
	expectedRevision: number,
): Promise<DesktopProjectSnapshot> {
	const result = await invoke<StoredProject>('project_save_trial_load');
	if (result.revision !== expectedRevision) {
		throw new Error('The saved project revision is missing or invalid.');
	}
	return decodeProject(result);
}

export async function createManualProject(): Promise<DesktopProjectSnapshot | null> {
	const draft = createSampleDraft();
	const chapterSix = createSampleChapterSix();
	const seed = encodeProject({ doc: draft.doc, order: originalOrder, chapterSix });
	const result = await invoke<StoredProject | null>('project_save_trial_create', seed);
	return result === null ? null : decodeProject(result);
}

export async function openManualProject(): Promise<DesktopProjectSnapshot | null> {
	const result = await invoke<StoredProject | null>('project_save_trial_open');
	return result === null ? null : decodeProject(result);
}

export function encodeProject(
	snapshot: Omit<DesktopProjectSnapshot, 'revision'>,
): Omit<StoredProject, 'revision'> {
	return {
		outline: JSON.stringify(snapshot.order),
		chapterFive: JSON.stringify(snapshot.doc.toJSON()),
		chapterSix: JSON.stringify(snapshot.chapterSix.toJSON()),
	};
}

export function writeDesktopProject(snapshot: DesktopProjectSnapshot): Promise<number> {
	return invoke<number>('project_save_trial_write', {
		...encodeProject(snapshot),
		revision: snapshot.revision,
	});
}

export function writeManualProject(
	attempt: string,
	baseRevision: number,
	snapshot: DesktopProjectSnapshot,
): Promise<number> {
	return invoke<number>('project_save_trial_manual_save', {
		...encodeProject(snapshot),
		attempt,
		baseRevision,
		revision: snapshot.revision,
	});
}

export function checkManualProjectSave(
	attempt: string,
	baseRevision: number,
): Promise<number | null> {
	return invoke('project_save_trial_manual_check_save', { attempt, baseRevision });
}

export function displaysOutlineOrder(sample: Element | null, order: ChapterOrder): boolean {
	const items = sample?.querySelectorAll('[data-chapter-id]');
	return (
		items?.length === 2 &&
		items[0].getAttribute('data-chapter-id') === order[0] &&
		items[1].getAttribute('data-chapter-id') === order[1]
	);
}
