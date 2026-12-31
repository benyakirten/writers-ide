import type { Page } from '@playwright/test';
import type { HistoryCaret } from '../../src/lib/editor/local-project/paged-chapter-endpoints';
import { mockDesktop, type Call } from './local-project';

type Chapter = { id: string; title: string };
type Revision = { commit: string; parent: string | null };
type Snapshot = Revision & {
	chapters: Chapter[];
	documents: Map<string, string>;
	caret?: HistoryCaret;
};
type RecordArgs = {
	baseCommit: string;
	chapters: Chapter[];
	edits: { id: string; document: string }[];
	retiredChapterIds: string[];
	caret?: HistoryCaret;
};
type MoveArgs = {
	baseCommit: string;
	direction: { kind: 'undo' | 'redo' } | { kind: 'visit'; commit: string };
	loaded: string[];
};
type CheckSaveArgs = { attempt: string; baseCommit: string };
type SaveArgs = CheckSaveArgs & { currentCommit: string };
type SaveReceipt = { commit: string; visibleFilesCurrent: boolean; indexCurrent: boolean };
type HistoryOptions = {
	desktopDefaults?: boolean;
	holdSave?: Promise<void>;
	holdRecordingReply?: Promise<void>;
	holdMove?: Promise<void>;
	fileUpdateInterval?: number;
	refuseFileUpdates?: boolean;
	loseSaveReply?: boolean;
	omitCaretMetadata?: boolean;
	fail?: 'record' | 'move';
	failChapter?: string;
	documents?: ReadonlyMap<string, string>;
};

export const projectTitle = 'Twelve chapters';
export const chapters = Array.from({ length: 12 }, (_, index) => ({
	id: (index + 1).toString(16).padStart(32, '0'),
	title: `Chapter ${index + 1}`,
}));

export function revisionId(index: number): string {
	return index.toString(16).padStart(2, '0').repeat(20);
}

export function openingText(chapter: number): string {
	return `Opening text of chapter ${chapter}.`;
}

function chapterDocument(...paragraphs: string[]): string {
	return JSON.stringify({
		type: 'doc',
		content: paragraphs.map((text) => ({ type: 'paragraph', content: [{ type: 'text', text }] })),
	});
}

export function fixtureDocument(chapter: number, prefix = ''): string {
	const opening = prefix + openingText(chapter);
	// Keep the end of each test destination out of view at normal startup and jump sizes.
	const count = chapter === 12 ? 90 : chapter === 1 || chapter === 4 ? 55 : 0;
	const extra = Array.from({ length: count }, (_, i) => `Chapter ${chapter}, paragraph ${i + 2}.`);
	return chapterDocument(opening, ...extra);
}

function summary({ commit, chapters }: Snapshot) {
	return { commit, title: projectTitle, chapters };
}

function revision({ commit, parent }: Snapshot): Revision {
	return { commit, parent };
}

export async function mockProjectHistory(page: Page, options: HistoryOptions = {}) {
	const documents = chapters.map(
		({ id }, index) => [id, options.documents?.get(id) ?? fixtureDocument(index + 1)] as const,
	);
	const initial = { commit: revisionId(1), parent: null, chapters, documents: new Map(documents) };
	const revisions = new Map<string, Snapshot>([[initial.commit, initial]]);
	const redo = new Map<string, string>();
	let saved: Snapshot = initial;
	let active: Snapshot = initial;
	let current: Snapshot | null = null;
	let saving = false;
	let fileUpdateInterval = options.fileUpdateInterval ?? null;
	let lastSave: (CheckSaveArgs & { receipt: SaveReceipt }) | undefined;

	function opened(): Snapshot {
		if (!current) {
			throw new Error('No project is open.');
		}
		return current;
	}

	function record({ baseCommit, chapters, edits, retiredChapterIds, caret }: RecordArgs): Revision {
		const base = opened();
		if (baseCommit !== base.commit) {
			throw new Error('The recording does not start at the current revision.');
		}
		if (options.fail === 'record') {
			throw new Error('Mock history record refused.');
		}
		const documents = new Map(base.documents);
		for (const id of retiredChapterIds) {
			documents.delete(id);
		}
		for (const { id, document } of edits) {
			documents.set(id, document);
		}
		if (
			JSON.stringify(chapters) === JSON.stringify(base.chapters) &&
			documents.size === base.documents.size &&
			[...documents].every(([id, document]) => base.documents.get(id) === document)
		) {
			return revision(base);
		}
		const commit = revisionId(revisions.size + 1);
		const next = {
			commit,
			parent: base.commit,
			chapters,
			documents,
			caret: options.omitCaretMetadata ? undefined : caret,
		};
		revisions.set(commit, next);
		redo.delete(base.commit);
		active = next;
		current = next;
		return revision(next);
	}

	async function move({ baseCommit, direction, loaded }: MoveArgs) {
		await options.holdMove;
		const base = opened();
		if (baseCommit !== base.commit) {
			throw new Error('The history request does not start at the current revision.');
		}
		if (options.fail === 'move') {
			throw new Error('Mock history move refused.');
		}
		const target =
			direction.kind === 'visit'
				? direction.commit
				: direction.kind === 'undo'
					? base.parent
					: redo.get(base.commit);
		if (!target || target === base.commit) {
			return null;
		}
		const next = revisions.get(target);
		if (!next) {
			throw new Error('This revision is not retained in the project.');
		}
		const ids = new Set([...base.documents.keys(), ...next.documents.keys()]);
		const changed = [...ids].filter((id) => base.documents.get(id) !== next.documents.get(id));
		const bodies: Record<string, string> = {};
		for (const id of changed) {
			const document = next.documents.get(id);
			if (document !== undefined && loaded.includes(id)) {
				bodies[id] = document;
			}
		}
		if (direction.kind === 'undo') {
			redo.set(next.commit, base.commit);
		}
		active = next;
		current = next;
		const caret =
			direction.kind === 'undo' ? base.caret : direction.kind === 'redo' ? next.caret : undefined;
		return { current: summary(next), changed, bodies, ...(caret && { caret }) };
	}

	async function save({ attempt, baseCommit, currentCommit }: SaveArgs) {
		const capture = opened();
		if (!attempt || baseCommit !== saved.commit || currentCommit !== capture.commit) {
			throw new Error('The history Save does not match the active and saved revisions.');
		}
		saving = true;
		try {
			await options.holdSave;
			if (options.refuseFileUpdates) {
				throw new Error('Project files changed outside the app.');
			}
			saved = capture;
			const receipt = { commit: capture.commit, visibleFilesCurrent: true, indexCurrent: true };
			lastSave = { attempt, baseCommit, receipt };
			if (options.loseSaveReply) {
				throw new Error('Mock Save reply lost after publication.');
			}
			return receipt;
		} finally {
			saving = false;
		}
	}

	function checkSave({ attempt, baseCommit }: CheckSaveArgs): SaveReceipt | null {
		opened();
		if (lastSave && lastSave.attempt === attempt && lastSave.baseCommit === baseCommit) {
			return lastSave.receipt;
		}
		if (saved.commit === baseCommit) {
			return null;
		}
		throw new Error('The saved Git commit does not match this save attempt.');
	}

	function invoke({ command, args }: Call) {
		if (saving) {
			throw new Error('Another project operation is in progress. Try again when it finishes.');
		}
		switch (command) {
			case 'local_project_open':
				current = active;
				lastSave = undefined;
				redo.clear();
				return { ...summary(active), publishedCommit: saved.commit };
			case 'local_project_chapter': {
				if (options.failChapter !== undefined && args?.id === options.failChapter) {
					throw new Error('Mock chapter read refused.');
				}
				const document = opened().documents.get(args?.id as string);
				if (document === undefined) {
					throw new Error(`Unexpected chapter ID: ${args?.id}`);
				}
				return document;
			}
			case 'local_project_record_history': {
				const result = record(args as RecordArgs);
				return options.holdRecordingReply?.then(() => result) ?? result;
			}
			case 'local_project_move_history':
				return move(args as MoveArgs);
			case 'local_project_preview_history': {
				opened();
				const target = revisions.get(args?.commit as string);
				if (!target) {
					throw new Error('This revision is not retained in the project.');
				}
				const chapter =
					target.chapters.find(({ id }) => id === args?.preferredChapter)?.id ??
					target.chapters[0]?.id ??
					null;
				return {
					revision: summary(target),
					chapter,
					document: chapter ? target.documents.get(chapter) : null,
				};
			}
			case 'local_project_history_revisions':
				opened();
				return [...revisions.values()].map(revision);
			case 'local_project_file_update_interval':
				opened();
				return fileUpdateInterval;
			case 'local_project_set_file_update_interval':
				opened();
				fileUpdateInterval = args?.seconds as number | null;
				return;
			case 'local_project_save_history':
				return save(args as SaveArgs);
			case 'local_project_check_save':
				return checkSave(args as CheckSaveArgs);
			case 'local_project_close':
				current = null;
				return;
			case 'local_project_finish_exit':
				if (current) {
					throw new Error('Close the project before exiting.');
				}
				return;
			default:
				throw new Error(`Unexpected command: ${command}`);
		}
	}

	return mockDesktop(
		page,
		invoke,
		options.desktopDefaults
			? { desktopDefaults: true, chapterEditor: true }
			: { gitUndoTrial: true },
	);
}
