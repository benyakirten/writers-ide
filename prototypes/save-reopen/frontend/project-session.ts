import type { Node, Slice } from 'prosemirror-model';
import { EditorState } from 'prosemirror-state';
import { createShareCopy, openShareCopy, SHARED_CHAPTER_ID } from './project-share-copy';
import {
	AuthoredProjectHistory,
	projectSelectionToLayout,
	type AuthoredSelection,
	type ProjectNote,
} from '../../../e2e/fixtures/word-processing/authored-project-history';
import {
	decodeMarkedContent,
	encodeMarkedContent,
} from '../../../e2e/fixtures/word-processing/layout-marker-model';
import {
	type AuthoredState,
	checkNoteLink,
	NOTE_ID,
	ProjectSessionHistory,
} from './project-session-history';
import {
	MAX_PAYLOAD_BYTES,
	type Catalog,
	type Item,
	type Payload,
	type Receipt,
	type SaveOptions,
	type SaveRequest,
	type StoredSnapshot,
} from './protocol';

export type ProjectSessionPort = {
	read: () => Promise<StoredSnapshot>;
	save: (request: SaveRequest, options: SaveOptions) => Promise<Receipt>;
};

type CurrentProject = AuthoredState & Readonly<{ revision: number }>;
export type ChapterPreview = Pick<AuthoredState, 'doc' | 'notes'>;
export type ShareReview = Readonly<{
	status: 'ready' | 'unchanged' | 'conflict' | 'dependency-conflict';
	base: ChapterPreview;
	current: ChapterPreview;
	incoming: ChapterPreview;
}>;
type SaveAttempt = { request: SaveRequest; pointCount: number };

const chapterItem: Item = Object.freeze({
	id: SHARED_CHAPTER_ID,
	parentId: null,
	position: 0,
	title: 'Chapter Five',
	format: 'application/vnd.wide.fixture-authored-blocks+json',
	formatVersion: 1,
});
const secondItem: Item = Object.freeze({
	id: 'chapter-6',
	parentId: null,
	position: 1,
	title: 'Chapter Six',
	format: 'text/plain',
	formatVersion: 1,
});
const noteItem: Item = Object.freeze({
	id: NOTE_ID,
	parentId: null,
	position: 2,
	title: 'Research note',
	format: 'application/vnd.wide.fixture-note+json',
	formatVersion: 1,
});
const noteReference = Object.freeze({ sourceId: chapterItem.id, targetId: noteItem.id });
const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
// A queued intent is a normal save, not a repeat of a pause or failure injection.
const queuedOptions: SaveOptions = Object.freeze({ pause: false, fail: false });

function matchesItem(item: Item | undefined, expected: Item): boolean {
	return (
		item?.id === expected.id &&
		item.parentId === expected.parentId &&
		item.position === expected.position &&
		item.title === expected.title &&
		item.format === expected.format &&
		item.formatVersion === expected.formatVersion
	);
}

function makeCatalog(revision: number, hasNote: boolean): Catalog {
	const items = Object.freeze(
		hasNote ? [chapterItem, secondItem, noteItem] : [chapterItem, secondItem],
	);
	const references = Object.freeze(hasNote ? [noteReference] : []);
	return Object.freeze({ revision, items, references });
}

function readPayload(payloads: readonly Payload[], id: string): Payload {
	const payload = payloads.find((candidate) => candidate?.id === id);
	if (!payload || !Array.isArray(payload.bytes) || payload.bytes.length > MAX_PAYLOAD_BYTES) {
		throw new Error(`Missing or invalid project payload: ${id}`);
	}
	const bytes = Array.from(payload.bytes);
	if (bytes.some((byte) => !Number.isInteger(byte) || byte < 0 || byte > 255)) {
		throw new Error(`Invalid project payload bytes: ${id}`);
	}
	return Object.freeze({ id, bytes: Object.freeze(bytes) });
}

function readNote(payload: Payload): ProjectNote {
	const text = decoder.decode(Uint8Array.from(payload.bytes));
	const value: unknown = JSON.parse(text);
	if (
		!value ||
		typeof value !== 'object' ||
		!('id' in value) ||
		value.id !== noteItem.id ||
		!('text' in value) ||
		typeof value.text !== 'string' ||
		Object.keys(value).length !== 2
	) {
		throw new Error('Invalid research note payload');
	}
	return Object.freeze({ id: value.id, text: value.text });
}

function readSnapshot({ catalog, payloads, history }: StoredSnapshot) {
	if (
		!Number.isSafeInteger(catalog?.revision) ||
		catalog.revision < 0 ||
		!Array.isArray(catalog.items) ||
		(catalog.items.length !== 2 && catalog.items.length !== 3) ||
		!Array.isArray(catalog.references) ||
		!Array.isArray(payloads) ||
		payloads.length !== catalog.items.length
	) {
		throw new Error('Invalid project snapshot shape or revision');
	}
	const hasNote = catalog.items.length === 3;
	const chapter = catalog.items.find((item) => item?.id === chapterItem.id);
	const second = catalog.items.find((item) => item?.id === secondItem.id);
	const note = catalog.items.find((item) => item?.id === noteItem.id);
	const reference = catalog.references[0];
	if (
		!matchesItem(chapter, chapterItem) ||
		!matchesItem(second, secondItem) ||
		(hasNote && !matchesItem(note, noteItem)) ||
		catalog.references.length !== Number(hasNote) ||
		(hasNote &&
			(reference?.sourceId !== noteReference.sourceId ||
				reference.targetId !== noteReference.targetId))
	) {
		throw new Error('Invalid project catalog items or note reference');
	}

	const chapterPayload = readPayload(payloads, chapterItem.id);
	const chapterText = decoder.decode(Uint8Array.from(chapterPayload.bytes));
	const doc = decodeMarkedContent(chapterText);
	const secondPayload = readPayload(payloads, secondItem.id);
	const secondChapter = decoder.decode(Uint8Array.from(secondPayload.bytes));
	const notePayload = hasNote ? readPayload(payloads, noteItem.id) : undefined;
	const notes = notePayload ? [readNote(notePayload)] : [];
	checkNoteLink(doc, hasNote);

	const stored: StoredSnapshot = Object.freeze({
		catalog: makeCatalog(catalog.revision, hasNote),
		payloads: Object.freeze(
			notePayload ? [chapterPayload, secondPayload, notePayload] : [chapterPayload, secondPayload],
		),
		history,
	});
	const tree = ProjectSessionHistory.open(doc, secondChapter, Object.freeze(notes), history);
	return { stored, tree };
}

function encodePayload(id: string, text: string): Payload {
	const encoded = encoder.encode(text);
	if (encoded.length > MAX_PAYLOAD_BYTES) {
		throw new Error(`Project payload exceeds the fixture limit: ${id}`);
	}
	const bytes = Object.freeze(Array.from(encoded));
	return Object.freeze({ id, bytes });
}

function sameSnapshot(left: StoredSnapshot, right: StoredSnapshot): boolean {
	// Validation fixes all catalog fields other than the revision and whether the note exists.
	return (
		left.catalog.revision === right.catalog.revision &&
		left.history === right.history &&
		left.payloads.length === right.payloads.length &&
		left.payloads.every(({ id, bytes }, index) => {
			const other = right.payloads[index];
			return (
				id === other.id &&
				bytes.length === other.bytes.length &&
				bytes.every((byte, offset) => byte === other.bytes[offset])
			);
		})
	);
}

function noteConflict(target: ChapterPreview, source: ChapterPreview): string | undefined {
	const existing = target.notes[0];
	const incoming = source.notes[0];
	if (existing && !incoming) {
		return 'This version would leave the research note without its link';
	}
	if (existing && incoming && existing.text !== incoming.text) {
		return 'The current draft has different text for the same research note';
	}
	return undefined;
}

function sameChapter(left: ChapterPreview, right: ChapterPreview): boolean {
	return left.doc.eq(right.doc) && left.notes[0]?.text === right.notes[0]?.text;
}

function readChapter({ doc, notes }: ChapterPreview): ChapterPreview {
	return Object.freeze({ doc, notes });
}

export class ProjectSession {
	#current: CurrentProject;
	#busy = false;
	#pending = false;
	#needsRetry = false;
	#message: string;
	#uncertain: SaveAttempt | undefined;
	#stored: StoredSnapshot;
	#savedPointCount: number;

	private constructor(
		private readonly port: ProjectSessionPort,
		private readonly onChange: () => void,
		private readonly history: ProjectSessionHistory,
		stored: StoredSnapshot,
	) {
		this.#stored = stored;
		this.#savedPointCount = stored.history === undefined ? 0 : history.count;
		this.#current = Object.freeze({ revision: this.storedRevision, ...history.current });
		this.#message = `Opened revision ${this.storedRevision}.`;
	}

	static async open(port: ProjectSessionPort, onChange: () => void): Promise<ProjectSession> {
		const { stored, tree } = readSnapshot(await port.read());
		return new ProjectSession(port, onChange, tree, stored);
	}

	get current(): CurrentProject {
		return this.#current;
	}

	get undoDepth(): number {
		return this.history.undoDepth;
	}

	get redoDepth(): number {
		return this.history.redoDepth;
	}

	get historyPoint(): number {
		return this.history.active;
	}

	get historyCount(): number {
		return this.history.count;
	}

	get storedRevision(): number {
		return this.#stored.catalog.revision;
	}

	get busy(): boolean {
		return this.#busy;
	}

	get pending(): boolean {
		return this.#pending;
	}

	get needsRetry(): boolean {
		return this.#needsRetry;
	}

	get autosaveState() {
		const revision = this.current.revision;
		// A queued intent will capture the latest accepted revision when the lane opens.
		const coveredRevision =
			this.#busy && this.#pending && !this.#needsRetry
				? revision
				: (this.#uncertain?.request.catalog.revision ?? this.storedRevision);
		return { revision, coveredRevision, needsRetry: this.#needsRetry };
	}

	get message(): string {
		return this.#message;
	}

	replaceAndAddNote(
		layout: Node,
		selection: AuthoredSelection,
		text: string,
		note: ProjectNote,
	): void {
		if (note.id !== noteItem.id || typeof note.text !== 'string') {
			throw new Error('Expected the fixture research note');
		}
		this.#replace(layout, selection, text, note);
	}

	replaceText(layout: Node, selection: AuthoredSelection, text: string): void {
		this.#replace(layout, selection, text);
	}

	pasteAcrossAdjacentParagraphs(layout: Node, selection: AuthoredSelection, slice: Slice): void {
		const { doc, notes } = this.current;
		const trial = new AuthoredProjectHistory(doc, notes);
		trial.pasteAcrossAdjacentParagraphs(layout, selection, slice);
		this.#recordReplacement(trial);
	}

	editNote(text: string): void {
		const { doc, notes, selection, secondChapter } = this.current;
		const note = notes[0];
		if (!note || typeof text !== 'string') {
			throw new RangeError('Expected an existing project note and text');
		}
		if (note.text === text) {
			return;
		}
		const updated = Object.freeze({ id: note.id, text });
		const state = Object.freeze({ doc, secondChapter, selection, notes: Object.freeze([updated]) });
		this.#record(state);
	}

	editSecondChapter(text: string): void {
		const { doc, notes, selection, secondChapter } = this.current;
		if (typeof text !== 'string') {
			throw new TypeError('Expected Chapter Six text');
		}
		if (text === secondChapter) {
			return;
		}
		const bytes = encoder.encode(text);
		if (bytes.length > MAX_PAYLOAD_BYTES || decoder.decode(bytes) !== text) {
			throw new Error('Chapter Six text exceeds the fixture limit or is not valid Unicode');
		}
		this.#record(Object.freeze({ doc, notes, selection, secondChapter: text }));
	}

	previewChapter(id: number): ChapterPreview {
		return readChapter(this.history.read(id));
	}

	applyChapter(id: number): void {
		const source = this.history.read(id);
		this.#applyChapter(source, source.selection);
	}

	get canExportShareCopy(): boolean {
		return (
			!this.#busy &&
			!this.#needsRetry &&
			this.#savedPointCount > 0 &&
			this.current.revision === this.storedRevision
		);
	}

	exportShareCopy(): string {
		if (!this.canExportShareCopy) {
			throw new Error('Save an edit to the project before exporting Chapter Five');
		}
		const { projectId, activeKey: baseId } = this.history;
		return createShareCopy({ projectId, baseId }, this.current);
	}

	reviewShareCopy(text: string): ShareReview {
		const returned = openShareCopy(text);
		if (returned.projectId !== this.history.projectId) {
			throw new Error('The share copy belongs to a different project');
		}
		const origin = this.history.baseOnActivePath(returned.baseId, this.#savedPointCount);
		const base = readChapter(origin);
		const current = readChapter(this.current);
		const incoming = readChapter(returned);
		let status: ShareReview['status'] = 'ready';
		if (sameChapter(base, incoming) || sameChapter(current, incoming)) {
			status = 'unchanged';
		} else if (!current.doc.eq(base.doc) && !current.doc.eq(incoming.doc)) {
			status = 'conflict';
		} else if (noteConflict(current, incoming)) {
			status = 'dependency-conflict';
		}
		return Object.freeze({ base, current, incoming, status });
	}

	applyShareCopy(text: string): boolean {
		const { status, incoming } = this.reviewShareCopy(text);
		if (status === 'unchanged') {
			return false;
		}
		if (status === 'conflict') {
			throw new Error('Chapter Five changed in both versions');
		}
		if (status === 'dependency-conflict') {
			throw new Error('The linked note conflicts with the project');
		}
		const { doc } = incoming;
		const { selection } = EditorState.create({ doc });
		const authoredSelection = projectSelectionToLayout(doc, doc, selection);
		this.#applyChapter(incoming, authoredSelection);
		return true;
	}

	#applyChapter(source: ChapterPreview, selection: AuthoredSelection): void {
		const target = this.current;
		const conflict = noteConflict(target, source);
		if (conflict) {
			throw new Error(conflict);
		}
		if (sameChapter(target, source)) {
			return;
		}
		const notes = target.notes.length ? target.notes : source.notes;
		const state = Object.freeze({
			doc: source.doc,
			notes,
			selection,
			secondChapter: target.secondChapter,
		});
		this.#record(state);
	}

	undo(): boolean {
		if (this.undoDepth === 0) {
			return false;
		}
		this.#checkNextRevision();
		this.history.undo();
		this.#advance();
		return true;
	}

	redo(): boolean {
		if (this.redoDepth === 0) {
			return false;
		}
		this.#checkNextRevision();
		this.history.redo();
		this.#advance();
		return true;
	}

	selectHistoryPoint(id: number): void {
		this.#checkNextRevision();
		if (this.history.select(id)) {
			this.#advance();
		}
	}

	async save(options: SaveOptions): Promise<void> {
		if (this.#busy) {
			this.#pending = true;
			this.onChange();
			return;
		}
		if (!this.#needsRetry && this.current.revision === this.storedRevision) {
			return;
		}
		let nextOptions = Object.freeze({ ...options });
		this.#busy = true;
		try {
			if (this.#uncertain) {
				this.#message = 'Checking disk before retry…';
				this.onChange();
				await this.#reconcile(this.#uncertain);
			}
			this.#needsRetry = false;
			while (this.current.revision > this.storedRevision) {
				this.#pending = false;
				await this.#write(nextOptions);
				if (!this.#pending) {
					break;
				}
				nextOptions = queuedOptions;
			}
			this.#pending = false;
		} catch (error) {
			this.#needsRetry = true;
			this.#message = `Retry required: ${String(error)}`;
		} finally {
			this.#busy = false;
			this.onChange();
		}
	}

	async verifyReopen(): Promise<{
		revision: number;
		doc: Node;
		secondChapter: string;
		notes: readonly ProjectNote[];
		undoDepth: number;
	}> {
		const reopened = await ProjectSession.open(this.port, () => {});
		const { revision, doc, secondChapter, notes } = reopened.current;
		return { revision, doc, secondChapter, notes, undoDepth: reopened.undoDepth };
	}

	#replace(layout: Node, selection: AuthoredSelection, text: string, note?: ProjectNote): void {
		const { doc, notes } = this.current;
		const trial = new AuthoredProjectHistory(doc, notes);
		if (note) {
			trial.replaceAndAddNote(layout, selection, text, note);
		} else {
			trial.replaceText(layout, selection, text);
		}
		this.#recordReplacement(trial);
	}

	#recordReplacement(trial: AuthoredProjectHistory): void {
		const { doc, notes, secondChapter } = this.current;
		const next = trial.current;
		if (next.notes.length === notes.length && next.doc.eq(doc)) {
			return;
		}
		checkNoteLink(next.doc, next.notes.length > 0);
		trial.undo();
		const state = Object.freeze({ ...next, secondChapter });
		this.#record(state, trial.current.selection);
	}

	#record(state: AuthoredState, undoSelection = this.current.selection): void {
		this.#checkNextRevision();
		this.history.append(state, undoSelection);
		this.#advance();
	}

	#checkNextRevision(): void {
		if (this.current.revision >= Number.MAX_SAFE_INTEGER) {
			throw new Error('Project revision exceeds the fixture limit');
		}
	}

	#advance(): void {
		const revision = this.current.revision + 1;
		this.#current = Object.freeze({ revision, ...this.history.current });
		this.onChange();
	}

	async #write(options: SaveOptions): Promise<void> {
		const { revision, doc, secondChapter, notes } = this.current;
		const expectedRevision = this.storedRevision;
		const catalog = makeCatalog(revision, notes.length > 0);
		const payloads = [
			encodePayload(chapterItem.id, encodeMarkedContent(doc)),
			encodePayload(secondItem.id, secondChapter),
		];
		const note = notes[0];
		if (note) {
			payloads.push(encodePayload(note.id, JSON.stringify(note)));
		}
		const history = this.history.capture();
		const attempt: SaveRequest = Object.freeze({
			expectedRevision,
			history,
			catalog,
			payloads: Object.freeze(payloads),
		});
		const save = { request: attempt, pointCount: this.history.count };
		this.#uncertain = save;
		this.#message = `Saving revision ${revision}…`;
		this.onChange();
		const receipt = await this.port.save(attempt, options);
		if (
			receipt?.revision !== revision ||
			!Number.isFinite(receipt.writeMs) ||
			receipt.writeMs < 0
		) {
			throw new Error(`Invalid save receipt for revision ${revision}`);
		}
		this.#confirm(save);
	}

	async #reconcile(save: SaveAttempt): Promise<void> {
		const { stored } = readSnapshot(await this.port.read());
		if (sameSnapshot(stored, save.request)) {
			this.#confirm(save);
		} else if (sameSnapshot(stored, this.#stored)) {
			this.#uncertain = undefined;
		} else {
			throw new Error(
				`Stored revision ${stored.catalog.revision} does not match the confirmed or attempted snapshot`,
			);
		}
	}

	#confirm({ request, pointCount }: SaveAttempt): void {
		this.#stored = request;
		this.#savedPointCount = pointCount;
		this.#uncertain = undefined;
		this.#message = `Saved revision ${this.storedRevision}.`;
	}
}
