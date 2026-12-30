import type { Node } from 'prosemirror-model';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ProjectAutosave } from '../../../../prototypes/save-reopen/frontend/project-autosave';
import {
	encodeMarkedContent,
	markerSchema,
} from '../../../../e2e/fixtures/word-processing/layout-marker-model';
import {
	ProjectSession,
	type ProjectSessionPort,
} from '../../../../prototypes/save-reopen/frontend/project-session';
import {
	appendShareParagraph,
	openShareCopy,
	MAX_SHARE_BYTES,
} from '../../../../prototypes/save-reopen/frontend/project-share-copy';
import type {
	Payload,
	Receipt,
	SaveRequest,
} from '../../../../prototypes/save-reopen/frontend/protocol';

type WireSnapshot = Awaited<ReturnType<ProjectSessionPort['read']>>;
const { doc, page, paragraph, pageEnd } = markerSchema.nodes;
const { bold, italic, link } = markerSchema.marks;
const chapter = {
	id: 'chapter',
	title: 'Chapter Five',
	parentId: null,
	position: 0,
	format: 'application/vnd.wide.fixture-authored-blocks+json',
	formatVersion: 1,
};
const secondChapter = {
	id: 'chapter-6',
	title: 'Chapter Six',
	parentId: null,
	position: 1,
	format: 'text/plain',
	formatVersion: 1,
};
const secondSeed = 'Chapter Six begins on the far shore.';
const secondEdit = 'Chapter Six continues inland.';
const noteItem = {
	id: 'research-1',
	title: 'Research note',
	parentId: null,
	position: 2,
	format: 'application/vnd.wide.fixture-note+json',
	formatVersion: 1,
};
const reference = { sourceId: chapter.id, targetId: noteItem.id };
const note = { id: noteItem.id, text: 'Check the map.' };
const normal = { pause: false, fail: false };
const paused = { pause: true, fail: false };
const revision = 7;

function authored(href?: string): Node {
	const linkMarks = href ? [link.create({ href })] : [];
	const content = [
		markerSchema.text('abcd', [...linkMarks, bold.create()]),
		markerSchema.text('efghijklmnop', [...linkMarks, italic.create()]),
	];
	const blocks = [paragraph.createChecked(null, content), pageEnd.createChecked()];
	return doc.createChecked(null, page.createChecked({ index: 0 }, blocks));
}

function bytes(text: string): number[] {
	return Array.from(new TextEncoder().encode(text));
}

function payload(id: string, text: string): Payload {
	return { id, bytes: bytes(text) };
}

function snapshot(document = authored(), withNote = false): WireSnapshot {
	const chapterPayload = payload(chapter.id, encodeMarkedContent(document));
	const secondPayload = payload(secondChapter.id, secondSeed);
	return {
		catalog: {
			revision,
			items: withNote ? [chapter, secondChapter, noteItem] : [chapter, secondChapter],
			references: withNote ? [reference] : [],
		},
		payloads: withNote
			? [chapterPayload, secondPayload, payload(note.id, JSON.stringify(note))]
			: [chapterPayload, secondPayload],
	};
}

function selectionAcross(document: Node, from: number, cut: number, to: number) {
	const block = document.child(0).child(0);
	const left = paragraph.createChecked(
		{ ...block.attrs, layoutOut: 'cut' },
		block.content.cut(0, cut),
	);
	const right = paragraph.createChecked(
		{ ...block.attrs, indent: 0, peer: true, layoutIn: 'cut' },
		block.content.cut(cut),
	);
	const firstPage = page.createChecked(null, left);
	const secondPage = page.createChecked({ index: 1 }, [right, document.child(0).child(1)]);
	const layout = doc.createChecked(null, [firstPage, secondPage]);
	return { layout, selection: { anchor: from + 2, head: firstPage.nodeSize + to - cut + 2 } };
}

function addNote(session: ProjectSession): void {
	const { layout, selection } = selectionAcross(session.current.doc, 2, 4, 6);
	session.replaceAndAddNote(layout, selection, 'NOTE', note);
}

function editChapter(session: ProjectSession): void {
	const { layout, selection } = selectionAcross(session.current.doc, 10, 11, 13);
	session.replaceText(layout, selection, 'NEW');
}

function gate() {
	let release!: () => void;
	const wait = new Promise<void>((resolve) => {
		release = resolve;
	});
	return { release, wait };
}

function fakeStore(initial = snapshot()) {
	let disk = initial;
	const read = vi.fn(async () => disk);
	const save = vi.fn<ProjectSessionPort['save']>();
	function commit(request: SaveRequest): Receipt {
		expect(request.expectedRevision).toBe(disk.catalog.revision);
		disk = { catalog: request.catalog, payloads: request.payloads, history: request.history };
		return { revision: disk.catalog.revision, writeMs: 1 };
	}
	save.mockImplementation(async (request) => commit(request));
	return {
		read,
		save,
		commit,
		setDisk: (next: WireSnapshot) => {
			disk = next;
		},
	};
}

function expectChapters(request: SaveRequest, expected: Node, second = secondSeed): void {
	expect(request.payloads[0]).toEqual(payload(chapter.id, encodeMarkedContent(expected)));
	expect(request.payloads[1]).toEqual(payload(secondChapter.id, second));
}

async function withAutosave(store: ProjectSessionPort) {
	const session = await ProjectSession.open(store, () => autosave.observe(session.autosaveState));
	const request = vi.fn(() => {
		void session.save(normal);
	});
	const autosave = new ProjectAutosave(request);
	autosave.observe(session.autosaveState);
	return { session, autosave, request };
}

describe('project-session autosave', () => {
	beforeEach(() => {
		vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] });
	});
	afterEach(() => {
		vi.clearAllTimers();
		vi.useRealTimers();
	});

	it('saves once after the last accepted change and ignores unchanged notifications', async () => {
		const store = fakeStore();
		const { session, autosave, request } = await withAutosave(store);
		await vi.advanceTimersByTimeAsync(6000);
		expect(request).not.toHaveBeenCalled();
		session.editSecondChapter('First edit');
		await vi.advanceTimersByTimeAsync(500);
		session.editSecondChapter('Second edit');
		await vi.advanceTimersByTimeAsync(800);
		autosave.observe(session.autosaveState);
		await vi.advanceTimersByTimeAsync(199);
		expect(request).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(1);
		expect(request).toHaveBeenCalledTimes(1);
		expect(session.storedRevision).toBe(revision + 2);
		expect(session.undoDepth).toBe(2);
		await vi.advanceTimersByTimeAsync(6000);
		expect(store.save).toHaveBeenCalledTimes(1);
	});

	it('requests a save at the maximum wait even when accepted edits continue', async () => {
		const store = fakeStore();
		const { session, request } = await withAutosave(store);
		session.editSecondChapter('Edit 0');
		for (let index = 1; index <= 6; index++) {
			await vi.advanceTimersByTimeAsync(800);
			session.editSecondChapter(`Edit ${index}`);
		}
		await vi.advanceTimersByTimeAsync(199);
		expect(request).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(1);
		expect(request).toHaveBeenCalledTimes(1);
		expectChapters(store.save.mock.calls[0][0], authored(), 'Edit 6');
	});

	it('lets manual capture cover the first edit and queues only one latest follow-up', async () => {
		const store = fakeStore();
		const hold = gate();
		store.save.mockImplementationOnce(async (captured) => {
			await hold.wait;
			return store.commit(captured);
		});
		const { session, request } = await withAutosave(store);
		session.editSecondChapter('Manual capture');
		await vi.advanceTimersByTimeAsync(500);
		const manual = session.save(paused);
		await vi.advanceTimersByTimeAsync(600);
		expect(request).not.toHaveBeenCalled();
		addNote(session);
		await vi.advanceTimersByTimeAsync(1000);
		expect(session.pending).toBe(true);
		expect(request).toHaveBeenCalledTimes(1);
		session.editNote('Latest linked note');
		await vi.advanceTimersByTimeAsync(6000);
		expect(request).toHaveBeenCalledTimes(1);
		expect(store.save).toHaveBeenCalledTimes(1);
		expectChapters(store.save.mock.calls[0][0], authored(), 'Manual capture');
		expect(store.save.mock.calls[0][0].payloads).toHaveLength(2);
		const latest = session.current;
		hold.release();
		await manual;
		expect(store.save).toHaveBeenCalledTimes(2);
		expect(store.save.mock.calls[1][0].payloads[2]).toEqual(
			payload(note.id, JSON.stringify(latest.notes[0])),
		);
		expect(session.current).toBe(latest);
		expect(session.storedRevision).toBe(latest.revision);
	});

	it('keeps the deadline of an edit not covered by an older save receipt', async () => {
		const store = fakeStore();
		const hold = gate();
		store.save.mockImplementationOnce(async (captured) => {
			await hold.wait;
			return store.commit(captured);
		});
		const { session, request } = await withAutosave(store);
		session.editSecondChapter('First capture');
		const manual = session.save(paused);
		await vi.advanceTimersByTimeAsync(100);
		session.editSecondChapter('Uncovered edit');
		await vi.advanceTimersByTimeAsync(800);
		hold.release();
		await manual;
		await vi.advanceTimersByTimeAsync(199);
		expect(request).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(1);
		expect(request).toHaveBeenCalledTimes(1);
		expect(session.storedRevision).toBe(revision + 2);
	});

	it('stays suspended after a lost receipt until an explicit retry reads disk', async () => {
		const store = fakeStore();
		store.save.mockImplementationOnce(async (captured) => {
			store.commit(captured);
			throw new Error('lost receipt');
		});
		const { session, request } = await withAutosave(store);
		session.editSecondChapter('Committed before the receipt was lost');
		await vi.advanceTimersByTimeAsync(1000);
		expect(session.needsRetry).toBe(true);
		session.editSecondChapter('Later unsaved work');
		await vi.advanceTimersByTimeAsync(10000);
		expect(request).toHaveBeenCalledTimes(1);
		expect(store.save).toHaveBeenCalledTimes(1);
		expect(store.read).toHaveBeenCalledTimes(1);
		await session.save(normal);
		expect(store.read).toHaveBeenCalledTimes(2);
		expect(store.read.mock.invocationCallOrder[1]).toBeLessThan(
			store.save.mock.invocationCallOrder[1],
		);
		expect(store.save.mock.calls[1][0].expectedRevision).toBe(revision + 1);
		expect(session.needsRetry).toBe(false);
		session.editSecondChapter('Autosave resumed');
		await vi.advanceTimersByTimeAsync(1000);
		expect(request).toHaveBeenCalledTimes(2);
		expect(session.storedRevision).toBe(revision + 3);
	});

	it('clears its pending timer on disposal', async () => {
		const store = fakeStore();
		const { session, autosave, request } = await withAutosave(store);
		session.editSecondChapter('Edit before disposal');
		autosave.dispose();
		await vi.advanceTimersByTimeAsync(6000);
		expect(request).not.toHaveBeenCalled();
	});
});

describe('save/reopen project session', () => {
	it('captures both chapters, the note and Undo tree before later edits', async () => {
		const store = fakeStore();
		const capture = gate();
		store.save.mockImplementationOnce(async (request) => {
			await capture.wait;
			return store.commit(request);
		});
		const onChange = vi.fn();
		const session = await ProjectSession.open(store, onChange);
		addNote(session);
		const old = session.current;
		expect(old.revision).toBe(revision + 1);
		const saving = session.save(paused);
		const [request, options] = store.save.mock.calls[0];
		expect(options).toEqual(paused);
		expect(session.busy).toBe(true);
		expect(request.catalog).toEqual({
			revision: old.revision,
			items: [chapter, secondChapter, noteItem],
			references: [reference],
		});
		expectChapters(request, old.doc);
		expect(request.payloads[2]).toEqual(payload(note.id, JSON.stringify(note)));
		expect(Object.isFrozen(request)).toBe(true);
		expect(Object.isFrozen(request.catalog.items)).toBe(true);
		expect(Object.isFrozen(request.payloads[1].bytes)).toBe(true);
		expect(Object.isFrozen(request.payloads[2].bytes)).toBe(true);

		editChapter(session);
		session.editNote('Check both maps.');
		session.editSecondChapter(secondEdit);
		const latest = session.current;
		expect(latest.revision).toBe(revision + 4);
		expect(latest.doc.eq(old.doc)).toBe(false);
		expect(latest.secondChapter).toBe(secondEdit);
		const seed = await session.verifyReopen();
		expect(seed).toEqual({
			revision,
			doc: seed.doc,
			secondChapter: secondSeed,
			notes: [],
			undoDepth: 0,
		});
		expect(seed.doc.eq(authored())).toBe(true);
		capture.release();
		await saving;

		expect(session.storedRevision).toBe(old.revision);
		expect(session.current).toBe(latest);
		expect(session.undoDepth).toBe(4);
		expect(onChange).toHaveBeenCalled();
		expectChapters(request, old.doc);
		expect(request.payloads[2]).toEqual(payload(note.id, JSON.stringify(note)));
		const reopened = await session.verifyReopen();
		expect(reopened).toEqual({
			revision: old.revision,
			doc: reopened.doc,
			secondChapter: secondSeed,
			notes: [note],
			undoDepth: 1,
		});
		const capturedSession = await ProjectSession.open(store, () => {});
		expect(capturedSession.historyCount).toBe(2);
		expect(reopened.doc.eq(old.doc)).toBe(true);
		expect(reopened.doc).not.toBe(old.doc);
		expect(reopened.doc.child(0).lastChild?.type).toBe(pageEnd);
		await session.save(normal);
		const [latestRequest] = store.save.mock.calls[1];
		expectChapters(latestRequest, latest.doc, secondEdit);
		const savedLatest = await session.verifyReopen();
		expect(savedLatest.doc.eq(latest.doc)).toBe(true);
		expect(savedLatest.secondChapter).toBe(secondEdit);
		expect(savedLatest.notes).toEqual(latest.notes);
		expect(savedLatest.undoDepth).toBe(4);
	});

	it('advances revisions for Undo and Redo and saves deletion of the note payload and reference', async () => {
		const store = fakeStore();
		const session = await ProjectSession.open(store, () => {});
		const before = session.current;
		expect(session.undo()).toBe(false);
		expect(session.redo()).toBe(false);
		expect(() => session.editNote('Missing')).toThrow(/existing/);
		expect(session.current).toBe(before);
		addNote(session);
		const edited = session.current;
		session.editNote(note.text);
		expect(session.current).toBe(edited);
		await session.save(normal);

		expect(session.undo()).toBe(true);
		expect(session.current).toMatchObject({ revision: revision + 2, notes: [] });
		expect(session.current.doc.eq(before.doc)).toBe(true);
		await session.save(normal);
		const [removed] = store.save.mock.calls[1];
		expect(removed.catalog).toEqual({
			revision: revision + 2,
			items: [chapter, secondChapter],
			references: [],
		});
		expect(removed.payloads).toHaveLength(2);
		expectChapters(removed, before.doc);
		expect(await session.verifyReopen()).toMatchObject({
			revision: revision + 2,
			notes: [],
			undoDepth: 0,
		});
		expect(session.redo()).toBe(true);
		expect(session.current).toEqual({ ...edited, revision: revision + 3 });
	});

	it('restores a fork, requires explicit choice at the fork, and undoes the restored alternate', async () => {
		const store = fakeStore();
		const session = await ProjectSession.open(store, () => {});
		const root = session.current;
		addNote(session);
		const alternate = session.current;
		session.undo();
		const alternateUndoSelection = session.current.selection;
		editChapter(session);
		const active = session.current;
		await session.save(normal);

		const reopened = await ProjectSession.open(store, () => {});
		expect(reopened.historyCount).toBe(3);
		expect(reopened.historyPoint).toBe(2);
		expect(reopened.current.doc.eq(active.doc)).toBe(true);
		expect(reopened.current.notes).toEqual([]);
		expect(reopened.undo()).toBe(true);
		expect(reopened.current.doc.eq(root.doc)).toBe(true);
		expect(reopened.redo()).toBe(false);
		reopened.selectHistoryPoint(1);
		expect(reopened.current.doc.eq(alternate.doc)).toBe(true);
		expect(reopened.current.notes).toEqual([note]);
		expect(reopened.undo()).toBe(true);
		expect(reopened.current.notes).toEqual([]);
		expect(reopened.current.selection).toEqual(alternateUndoSelection);
	});

	it('previews an alternate without changing the live state, history or stored revision', async () => {
		const store = fakeStore();
		const notify = vi.fn();
		const session = await ProjectSession.open(store, notify);
		addNote(session);
		const source = session.current;
		const sourceId = session.historyPoint;
		session.undo();
		const before = session.current;
		notify.mockClear();

		const preview = session.previewChapter(sourceId);
		expect(preview).toEqual({ doc: source.doc, notes: [note] });
		for (const invalid of [-1, 0.5, session.historyCount]) {
			expect(() => session.previewChapter(invalid)).toThrow();
		}
		expect(session.current).toBe(before);
		expect(session.historyPoint).toBe(0);
		expect(session.historyCount).toBe(2);
		expect(session.undoDepth).toBe(0);
		expect(session.redoDepth).toBe(1);
		expect(session.storedRevision).toBe(revision);
		expect(notify).not.toHaveBeenCalled();
		expect(store.save).not.toHaveBeenCalled();
	});

	it('applies a missing linked note with Chapter Five and restores both sides of Undo after reopening', async () => {
		const store = fakeStore();
		const session = await ProjectSession.open(store, () => {});
		addNote(session);
		const source = session.current;
		const sourceId = session.historyPoint;
		session.undo();
		editChapter(session);
		session.editSecondChapter(secondEdit);
		const destination = session.current;
		const destinationId = session.historyPoint;
		const depth = session.undoDepth;
		const count = session.historyCount;

		session.applyChapter(sourceId);
		const applied = session.current;
		const appliedId = session.historyPoint;
		expect(applied.revision).toBe(destination.revision + 1);
		expect(applied.doc.eq(source.doc)).toBe(true);
		expect(applied.notes).toEqual([note]);
		expect(applied.secondChapter).toBe(secondEdit);
		expect(session.undoDepth).toBe(depth + 1);
		expect(session.historyCount).toBe(count + 1);
		await session.save(normal);
		const [request] = store.save.mock.calls[0];
		expectChapters(request, source.doc, secondEdit);
		expect(request.catalog.references).toEqual([reference]);
		expect(request.payloads[2]).toEqual(payload(note.id, JSON.stringify(note)));

		const reopened = await ProjectSession.open(store, () => {});
		expect(reopened.historyPoint).toBe(appliedId);
		expect(reopened.current.doc.eq(source.doc)).toBe(true);
		expect(reopened.current).toMatchObject({ secondChapter: secondEdit, notes: [note] });
		expect(reopened.undo()).toBe(true);
		expect(reopened.historyPoint).toBe(destinationId);
		expect(reopened.current.doc.eq(destination.doc)).toBe(true);
		expect(reopened.current).toMatchObject({ secondChapter: secondEdit, notes: [] });
		expect(reopened.current.selection).toEqual(destination.selection);
		expect(reopened.redo()).toBe(true);
		expect(reopened.historyPoint).toBe(appliedId);
		expect(reopened.current.doc.eq(source.doc)).toBe(true);
		expect(reopened.current).toMatchObject({ secondChapter: secondEdit, notes: [note] });
		reopened.selectHistoryPoint(sourceId);
		expect(reopened.current).toMatchObject({ secondChapter: secondSeed, notes: [note] });
		expect(reopened.current.doc.eq(source.doc)).toBe(true);
	});

	it('accepts an identical linked note and makes reapplying the same chapter a no-op', async () => {
		const store = fakeStore();
		const notify = vi.fn();
		const session = await ProjectSession.open(store, notify);
		addNote(session);
		editChapter(session);
		const source = session.current;
		const sourceId = session.historyPoint;
		session.undo();
		session.editSecondChapter(secondEdit);
		const destination = session.current;
		expect(destination.doc.eq(source.doc)).toBe(false);
		expect(destination.notes).toEqual([note]);

		session.applyChapter(sourceId);
		const applied = session.current;
		expect(applied.revision).toBe(destination.revision + 1);
		expect(applied.doc.eq(source.doc)).toBe(true);
		expect(applied).toMatchObject({ secondChapter: secondEdit, notes: [note] });
		const point = session.historyPoint;
		const count = session.historyCount;
		notify.mockClear();
		session.applyChapter(sourceId);
		expect(session.current).toBe(applied);
		expect(session.historyPoint).toBe(point);
		expect(session.historyCount).toBe(count);
		expect(notify).not.toHaveBeenCalled();
	});

	it('rejects conflicting note text without changing either draft or the redo path', async () => {
		const notify = vi.fn();
		const session = await ProjectSession.open(fakeStore(), notify);
		addNote(session);
		editChapter(session);
		const source = session.current;
		const sourceId = session.historyPoint;
		session.undo();
		session.editNote('Check the other map.');
		session.editSecondChapter(secondEdit);
		session.undo();
		const before = session.current;
		const point = session.historyPoint;
		const count = session.historyCount;
		notify.mockClear();

		expect(() => session.applyChapter(sourceId)).toThrow();
		expect(session.current).toBe(before);
		expect(session.historyPoint).toBe(point);
		expect(session.historyCount).toBe(count);
		expect(session.redoDepth).toBe(1);
		expect(session.previewChapter(sourceId)).toEqual({ doc: source.doc, notes: [note] });
		expect(notify).not.toHaveBeenCalled();
	});

	it('exports only selected content and applies a returned copy after a fresh open', async () => {
		const store = fakeStore();
		const exporter = await ProjectSession.open(store, () => {});
		expect(() => exporter.exportShareCopy()).toThrow(/Save/);
		addNote(exporter);
		exporter.editSecondChapter('Private Chapter Six');
		await exporter.save(normal);
		const copy = exporter.exportShareCopy();
		const wire = JSON.parse(copy);
		expect(Object.keys(wire).sort()).toEqual([
			'baseId',
			'chapter',
			'chapterId',
			'note',
			'projectId',
			'version',
		]);
		expect(copy).not.toContain('Private Chapter Six');
		const shared = openShareCopy(copy);
		expect(shared.doc.eq(exporter.current.doc)).toBe(true);
		expect(shared.notes).toEqual([note]);
		const returned = appendShareParagraph(copy, 'A returned paragraph.');
		const edited = openShareCopy(returned);
		expect(edited.baseId).toBe(shared.baseId);
		expect(edited.projectId).toBe(shared.projectId);
		expect(edited.doc.child(0).lastChild?.textContent).toBe('A returned paragraph.');

		const destination = await ProjectSession.open(store, () => {});
		destination.editSecondChapter(secondEdit);
		const before = destination.current;
		expect(destination.reviewShareCopy(copy).status).toBe('unchanged');
		expect(destination.reviewShareCopy(returned).status).toBe('ready');
		expect(destination.current).toBe(before);
		expect(destination.applyShareCopy(returned)).toBe(true);
		expect(destination.applyShareCopy(returned)).toBe(false);
		expect(destination.current.revision).toBe(before.revision + 1);
		await destination.save(normal);
		const reopened = await ProjectSession.open(store, () => {});
		expect(reopened.current.doc.eq(edited.doc)).toBe(true);
		expect(reopened.current.secondChapter).toBe(secondEdit);
		expect(reopened.undo()).toBe(true);
		expect(reopened.current.doc.eq(before.doc)).toBe(true);
		expect(reopened.current.secondChapter).toBe(secondEdit);
	});

	it('refuses returns from a different project, unknown base, or another active path', async () => {
		const store = fakeStore();
		const session = await ProjectSession.open(store, () => {});
		addNote(session);
		await session.save(normal);
		const copy = session.exportShareCopy();
		const wire = JSON.parse(copy);
		const other = await ProjectSession.open(fakeStore(), () => {});
		expect(() => other.reviewShareCopy(copy)).toThrow(/different project/);
		const wrongBase = JSON.stringify({ ...wire, baseId: crypto.randomUUID() });
		expect(() => session.reviewShareCopy(wrongBase)).toThrow(/not available/);
		session.undo();
		session.editSecondChapter(secondEdit);
		const before = session.current;
		expect(() => session.applyShareCopy(copy)).toThrow(/not on the active path/);
		expect(session.current).toBe(before);
	});

	it('rejects malformed or oversized files and reports incompatible note edits', async () => {
		const store = fakeStore();
		const session = await ProjectSession.open(store, () => {});
		addNote(session);
		await session.save(normal);
		const copy = session.exportShareCopy();
		const wire = JSON.parse(copy);
		for (const invalid of [
			JSON.stringify({ ...wire, chapterId: secondChapter.id }),
			JSON.stringify({ ...wire, note: null }),
			JSON.stringify({ ...wire, secondChapter: secondEdit }),
			' '.repeat(MAX_SHARE_BYTES + 1),
		]) {
			expect(() => session.reviewShareCopy(invalid)).toThrow();
		}
		const returned = appendShareParagraph(copy, 'Returned text.');
		session.editNote('New local research.');
		const before = session.current;
		expect(session.reviewShareCopy(returned).status).toBe('dependency-conflict');
		expect(() => session.applyShareCopy(returned)).toThrow(/note conflicts/);
		expect(session.current).toBe(before);
	});

	it('will not remove a linked note by applying an alternate with no note', async () => {
		const store = fakeStore();
		const session = await ProjectSession.open(store, () => {});
		const withoutNote = session.historyPoint;
		addNote(session);
		const before = session.current;
		expect(() => session.applyChapter(withoutNote)).toThrow(/without its link/);
		expect(session.current).toBe(before);
		expect(session.historyCount).toBe(2);
	});

	it('refuses malformed history including a broken alternate even when the active bytes match', async () => {
		const store = fakeStore();
		const session = await ProjectSession.open(store, () => {});
		addNote(session);
		session.undo();
		editChapter(session);
		await session.save(normal);
		const disk = await store.read();
		const tree = JSON.parse(disk.history!);
		const [root, alternate, active] = tree.nodes;
		expect(tree.version).toBe(3);
		expect([root.secondChapter, alternate.secondChapter, active.secondChapter]).toEqual([
			secondSeed,
			secondSeed,
			secondSeed,
		]);
		const invalid = [
			JSON.stringify({ ...tree, version: 2 }),
			JSON.stringify({ ...tree, nodes: [root, { ...alternate, key: root.key }, active] }),
			JSON.stringify({
				...tree,
				nodes: [root, { ...alternate, secondChapter: undefined }, active],
			}),
			JSON.stringify({
				...tree,
				nodes: [root, alternate, { ...active, secondChapter: secondEdit }],
			}),
			JSON.stringify({ ...tree, active: 99 }),
			JSON.stringify({ ...tree, active: 1 }),
			JSON.stringify({ ...tree, nodes: [root, { ...alternate, parent: 1 }, active] }),
			JSON.stringify({ ...tree, nodes: [root, { ...alternate, note: null }, active] }),
			JSON.stringify({
				...tree,
				nodes: [root, { ...alternate, selection: { anchor: 0, head: 0 } }, active],
			}),
			JSON.stringify({ ...tree, nodes: [root, { ...alternate, undoSelection: null }, active] }),
			' '.repeat(256 * 1024 + 1),
		];
		for (const history of invalid) {
			store.setDisk({ ...disk, history });
			await expect(ProjectSession.open(store, () => {})).rejects.toThrow();
		}
	});

	it('refuses to overwrite a different tree after a lost receipt even when current payloads match', async () => {
		const store = fakeStore();
		store.save.mockRejectedValueOnce(new Error('lost acknowledgment'));
		const session = await ProjectSession.open(store, () => {});
		addNote(session);
		session.undo();
		editChapter(session);
		await session.save(normal);
		const [attempt] = store.save.mock.calls[0];
		const tree = JSON.parse(attempt.history!);
		tree.nodes[1].note = 'A different alternate';
		store.commit({ ...attempt, history: JSON.stringify(tree) });
		await session.save(normal);
		expect(store.save).toHaveBeenCalledTimes(1);
		expect(session.needsRetry).toBe(true);
		expect(session.message).toContain('does not match');
	});

	it('refuses a new point at the limit without dropping a retained point', async () => {
		const store = fakeStore();
		const session = await ProjectSession.open(store, () => {});
		addNote(session);
		for (let index = 2; index < 16; index++) {
			session.editNote(`Note at point ${index}`);
		}
		const full = session.current;
		expect(() => session.editNote('One too many')).toThrow(/point limit/);
		expect(session.current).toBe(full);
		await session.save(normal);
		const reopened = await ProjectSession.open(store, () => {});
		expect(reopened.historyCount).toBe(16);
		reopened.selectHistoryPoint(1);
		expect(reopened.current.notes).toEqual([note]);
	});

	it('coalesces requests and uses normal options to save the latest accepted revision', async () => {
		const store = fakeStore();
		const first = gate();
		store.save.mockImplementationOnce(async (request) => {
			await first.wait;
			return store.commit(request);
		});
		const session = await ProjectSession.open(store, () => {});
		await session.save(normal);
		expect(store.save).not.toHaveBeenCalled();
		addNote(session);
		const saving = session.save(paused);
		await session.save(paused);
		session.editNote('Intermediate');
		await session.save({ pause: true, fail: true });
		editChapter(session);
		session.editNote('Latest');
		expect(session.pending).toBe(true);
		expect(store.save).toHaveBeenCalledTimes(1);
		first.release();
		await saving;

		expect(store.save).toHaveBeenCalledTimes(2);
		const [queued, options] = store.save.mock.calls[1];
		expect(options).toEqual(normal);
		expect(queued.expectedRevision).toBe(revision + 1);
		expect(queued.catalog.revision).toBe(revision + 4);
		expectChapters(queued, session.current.doc);
		expect(queued.payloads[2]).toEqual(
			payload(note.id, JSON.stringify({ ...note, text: 'Latest' })),
		);
		expect(session.storedRevision).toBe(session.current.revision);
		expect(session.pending).toBe(false);
		expect(session.busy).toBe(false);
	});

	it('stops the queue after rollback and retries only after confirming the complete base', async () => {
		const store = fakeStore();
		const first = gate();
		store.save.mockImplementationOnce(async () => {
			await first.wait;
			throw new Error('rolled back');
		});
		const session = await ProjectSession.open(store, () => {});
		addNote(session);
		const saving = session.save({ pause: true, fail: true });
		session.editNote('Live edit');
		await session.save(normal);
		first.release();
		await saving;

		expect(store.save).toHaveBeenCalledTimes(1);
		expect(session.storedRevision).toBe(revision);
		expect(session.needsRetry).toBe(true);
		expect(session.pending).toBe(true);
		expect(session.message).toContain('rolled back');
		const live = session.current;
		await session.save(normal);
		expect(store.read).toHaveBeenCalledTimes(2);
		expect(store.save).toHaveBeenCalledTimes(2);
		expect(session.storedRevision).toBe(live.revision);
		expect(session.current).toBe(live);
		expect(session.undoDepth).toBe(2);
		expect(session.needsRetry).toBe(false);
		expect(session.pending).toBe(false);
	});

	it.each([Number.NaN, Infinity, revision + 99])(
		'will not trust receipt revision %s',
		async (ack) => {
			const store = fakeStore();
			store.save.mockImplementationOnce(async (request) => {
				store.commit(request);
				return { revision: ack, writeMs: 1 };
			});
			const session = await ProjectSession.open(store, () => {});
			addNote(session);
			const captured = session.current;
			await session.save(normal);
			expect(session.storedRevision).toBe(revision);
			expect(session.needsRetry).toBe(true);
			await session.save(normal);
			expect(store.save).toHaveBeenCalledTimes(1);
			expect(session.storedRevision).toBe(captured.revision);
			expect(session.needsRetry).toBe(false);
			expect(session.current).toBe(captured);
		},
	);

	it.each(['base bytes', 'attempted bytes', 'second chapter bytes', 'unexpected revision'])(
		'refuses to overwrite disk after an uncertain save with mismatched %s',
		async (mismatch) => {
			const initial = snapshot();
			const store = fakeStore(initial);
			store.save.mockRejectedValueOnce(new Error('lost acknowledgment'));
			const session = await ProjectSession.open(store, () => {});
			addNote(session);
			await session.save(normal);
			const [attempt] = store.save.mock.calls[0];
			if (mismatch === 'base bytes') {
				const changed = payload(chapter.id, ` ${encodeMarkedContent(authored())}`);
				store.setDisk({ ...initial, payloads: [changed, initial.payloads[1]] });
			} else if (mismatch === 'attempted bytes') {
				const changed = payload(note.id, JSON.stringify({ ...note, text: 'Other note' }));
				store.setDisk({ ...attempt, payloads: [...attempt.payloads.slice(0, 2), changed] });
			} else if (mismatch === 'second chapter bytes') {
				const changed = payload(secondChapter.id, secondEdit);
				store.setDisk({ ...initial, payloads: [initial.payloads[0], changed] });
			} else {
				store.setDisk({ ...initial, catalog: { ...initial.catalog, revision: revision + 100 } });
			}
			await session.save(normal);
			expect(store.save).toHaveBeenCalledTimes(1);
			expect(session.needsRetry).toBe(true);
			expect(session.storedRevision).toBe(revision);
			expect(session.message).toContain('does not match');
		},
	);

	it('accepts a note link on several formatted text nodes on reopen', async () => {
		const document = authored('#research-1');
		const store = fakeStore(snapshot(document, true));
		const session = await ProjectSession.open(store, () => {});
		expect(session.current.doc.eq(document)).toBe(true);
		expect(session.current.notes).toEqual([note]);
		expect(session.undoDepth).toBe(0);
	});

	it('does not advance history for an identical replacement', async () => {
		const store = fakeStore();
		const session = await ProjectSession.open(store, () => {});
		const before = session.current;
		const { layout, selection } = selectionAcross(before.doc, 10, 11, 13);
		session.replaceText(layout, selection, 'klm');
		expect(session.current).toBe(before);
		expect(session.undoDepth).toBe(0);
	});

	it('does not change the model or redo path when replacement would remove the only note link', async () => {
		const store = fakeStore();
		const session = await ProjectSession.open(store, () => {});
		addNote(session);
		session.editNote('Undo this');
		session.undo();
		const before = session.current;
		const { layout, selection } = selectionAcross(before.doc, 1, 4, 7);
		expect(() => session.replaceText(layout, selection, 'No link')).toThrow(/link/);
		expect(session.current).toBe(before);
		expect(session.redoDepth).toBe(1);
	});

	it('rejects malformed catalogs, payloads, authored blocks and references before opening', async () => {
		const initial = snapshot();
		const linked = snapshot(authored('#research-1'), true);
		const [first, second] = initial.payloads;
		const invalid: WireSnapshot[] = [
			{ ...initial, catalog: { ...initial.catalog, revision: -1 } },
			{
				...initial,
				catalog: { ...initial.catalog, items: [{ ...chapter, title: 'Wrong' }, secondChapter] },
			},
			{
				...initial,
				catalog: { ...initial.catalog, items: [{ ...chapter, formatVersion: 2 }, secondChapter] },
			},
			{
				...initial,
				catalog: { ...initial.catalog, items: [{ ...chapter, parentId: note.id }, secondChapter] },
			},
			{ ...initial, catalog: { ...initial.catalog, items: [chapter] } },
			{
				...initial,
				catalog: {
					...initial.catalog,
					items: [chapter, { ...secondChapter, format: 'text/html' }],
				},
			},
			{ ...initial, payloads: [first] },
			{ ...initial, payloads: [{ id: chapter.id, bytes: [256] }, second] },
			{ ...initial, payloads: [{ id: chapter.id, bytes: [0xff] }, second] },
			{ ...initial, payloads: [first, { ...second, bytes: [0xff] }] },
			{ ...initial, payloads: [payload(chapter.id, JSON.stringify(authored().toJSON())), second] },
			{ ...linked, catalog: { ...linked.catalog, references: [reference, reference] } },
			{
				...linked,
				catalog: { ...linked.catalog, references: [{ sourceId: note.id, targetId: chapter.id }] },
			},
			{ ...linked, payloads: [linked.payloads[0], second, linked.payloads[0]] },
			{
				...linked,
				payloads: [linked.payloads[0], second, payload(note.id, '{"id":"wrong","text":"text"}')],
			},
			snapshot(authored('#research-1')),
			snapshot(authored('#research-10'), true),
		];
		for (const input of invalid) {
			const store = fakeStore(input);
			const notify = vi.fn();
			await expect(ProjectSession.open(store, notify)).rejects.toThrow();
			expect(notify).not.toHaveBeenCalled();
			expect(store.save).not.toHaveBeenCalled();
		}
	});
});
