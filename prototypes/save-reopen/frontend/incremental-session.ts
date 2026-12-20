import { Fragment, type Node } from 'prosemirror-model';
import {
	decodeMarkedContent,
	encodeMarkedContent,
	markerSchema,
} from '../../../e2e/fixtures/word-processing/layout-marker-model';
import type {
	IncrementalBody,
	IncrementalCatalog,
	IncrementalItem,
	IncrementalPort,
	IncrementalReceipt,
	IncrementalRequest,
} from './incremental-protocol';
import { MAX_PAYLOAD_BYTES, type SaveOptions } from './protocol';

const chapterId = 'chapter';
const movedId = 'chapter-6';
const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { ignoreBOM: true });

type Draft = Readonly<{ doc: Node; note?: string; parentId: string }>;
type UndoEntry = Readonly<{ revision: number; before: Draft }>;
type Startup = Readonly<{
	catalogMs: number;
	bodyMs: number;
	catalogReadMs: number;
	bodyReadMs: number;
	readBodies: number;
}>;
type SaveTiming = IncrementalReceipt &
	Readonly<{
		captureMs: number;
		roundTripMs: number;
		bridgeOverheadMs: number;
	}>;

type ChapterDecodeTiming = Partial<Record<'parse' | 'authored' | 'projection' | 'total', number>>;

export type ChapterLoadObservation = {
	catalog?: { result: IncrementalCatalog; invokeMs: number };
	body?: { result: IncrementalBody; invokeMs: number };
	decodeMs: ChapterDecodeTiming;
};

function decodeChapter(text: string, timing?: ChapterDecodeTiming): Node {
	if (!timing) {
		return decodeMarkedContent(text);
	}
	const start = performance.now();
	const doc = decodeMarkedContent(text, (phase, ms) => {
		timing[phase] = ms;
	});
	timing.total = performance.now() - start;
	return doc;
}

async function loadChapter(
	port: IncrementalPort,
	catalog: IncrementalCatalog,
	observation?: ChapterLoadObservation,
) {
	const item = catalog.items.find(({ id }) => id === chapterId);
	const moved = catalog.items.find(({ id }) => id === movedId);
	if (
		item?.kind !== 'chapter' ||
		item.bodyVersion === null ||
		moved?.kind !== 'chapter' ||
		!moved.parentId
	) {
		throw new Error('The incremental catalog is missing its fixture chapters');
	}
	const bodyStart = observation ? performance.now() : 0;
	const body = await port.body(catalog.point, chapterId);
	if (observation) {
		observation.body = { result: body, invokeMs: performance.now() - bodyStart };
	}
	if (body.version !== item.bodyVersion) {
		throw new Error('The chapter body did not match its catalog version');
	}
	const doc = decodeChapter(body.text, observation?.decodeMs);
	const draft: Draft = Object.freeze({ doc, parentId: moved.parentId });
	return { draft, readMs: body.readMs };
}

function checkEditorDocument(doc: Node): void {
	const page = doc.firstChild;
	if (
		doc.type !== markerSchema.nodes.doc ||
		doc.childCount !== 1 ||
		page?.type !== markerSchema.nodes.page
	) {
		throw new Error('The fixture only edits one authored bootstrap page');
	}
	doc.check();
}

function bounded(text: string): string {
	const bytes = encoder.encode(text);
	if (bytes.length > MAX_PAYLOAD_BYTES || decoder.decode(bytes) !== text) {
		throw new Error('The authored body exceeds the fixture limit or cannot be encoded as UTF-8');
	}
	return text;
}

function checkReceipt(receipt: IncrementalReceipt, request: IncrementalRequest): void {
	if (receipt.revision !== request.expectedRevision + 1) {
		throw new Error('Unexpected committed revision');
	}
	const { action, expectedPoint } = request;
	if (action.kind === 'select') {
		if (
			receipt.point !== action.point ||
			receipt.bodyWrites !== 0 ||
			receipt.placementWrites !== 0
		) {
			throw new Error('Unexpected saved Undo receipt');
		}
		return;
	}
	const bodyWrites = Number(action.chapter !== undefined) + Number(action.note !== undefined);
	if (
		!Number.isSafeInteger(receipt.point) ||
		receipt.point <= expectedPoint ||
		receipt.parent !== expectedPoint ||
		receipt.bodyWrites !== bodyWrites ||
		receipt.placementWrites !== Number(action.moveTo !== undefined)
	) {
		throw new Error('Unexpected incremental append receipt');
	}
}

export class IncrementalSession {
	#draft: Draft;
	#storedDraft: Draft;
	#items: readonly IncrementalItem[];
	#point: number;
	#parent: number | null;
	#storedPoint: number;
	#storedRevision: number;
	#workingRevision = 0;
	#storedWorkingRevision = 0;
	#undo: UndoEntry[] = [];
	#navigating = false;
	#busy = false;
	#lastSave?: SaveTiming;

	private constructor(
		private readonly port: IncrementalPort,
		private readonly onChange: () => void,
		catalog: IncrementalCatalog,
		draft: Draft,
		readonly startup: Startup,
	) {
		this.#draft = draft;
		this.#storedDraft = draft;
		this.#items = catalog.items;
		this.#point = catalog.point;
		this.#parent = catalog.parent;
		this.#storedPoint = catalog.point;
		this.#storedRevision = catalog.revision;
	}

	static async open(
		port: IncrementalPort,
		onChange: () => void,
		observation?: ChapterLoadObservation,
	): Promise<IncrementalSession> {
		const catalogStart = performance.now();
		const catalog = await port.catalog();
		const catalogMs = performance.now() - catalogStart;
		if (observation) {
			observation.catalog = { result: catalog, invokeMs: catalogMs };
		}
		if (catalog.point !== catalog.savedPoint) {
			throw new Error('Active catalog did not match the saved point');
		}
		const bodyStart = performance.now();
		const { draft, readMs } = await loadChapter(port, catalog, observation);
		const bodyMs = performance.now() - bodyStart;
		const startup = Object.freeze({
			catalogMs,
			bodyMs,
			catalogReadMs: catalog.readMs,
			bodyReadMs: readMs,
			readBodies: 1,
		});
		return new IncrementalSession(port, onChange, catalog, draft, startup);
	}

	get current() {
		return { ...this.#draft, point: this.#point };
	}

	get outline(): readonly { id: string; title: string; parentId: string | null }[] {
		return this.#items.map(({ id, title, parentId }) => ({
			id,
			title,
			parentId: id === movedId ? this.#draft.parentId : parentId,
		}));
	}

	get parent(): number | null {
		return this.#parent;
	}

	get workingRevision(): number {
		return this.#workingRevision;
	}

	get storedWorkingRevision(): number {
		return this.#storedWorkingRevision;
	}

	get storedRevision(): number {
		return this.#storedRevision;
	}

	get storedPoint(): number {
		return this.#storedPoint;
	}

	get busy(): boolean {
		return this.#busy;
	}

	get lastSave(): SaveTiming | undefined {
		return this.#lastSave;
	}

	get canUndo(): boolean {
		return (
			!this.#busy &&
			!this.#navigating &&
			this.#point === this.#storedPoint &&
			(this.#undo.length > 0 || this.#parent !== null)
		);
	}

	editChapter(doc: Node): void {
		this.#checkEditing();
		if (doc.eq(this.#draft.doc)) {
			return;
		}
		checkEditorDocument(doc);
		this.#record(Object.freeze({ ...this.#draft, doc }));
	}

	groupEdit(text: string, noteText: string): void {
		this.#checkEditing();
		if (this.#draft.parentId !== 'book-a' || !text.trim() || !noteText.trim()) {
			throw new Error('The grouped edit needs text and a chapter still in Book One');
		}
		bounded(noteText);
		const doc = this.#draft.doc;
		const page = doc.child(0);
		const paragraph = markerSchema.nodes.paragraph.createChecked(null, markerSchema.text(text));
		const content = page.content.append(Fragment.from(paragraph));
		const updated = page.copy(content);
		const next = doc.copy(doc.content.replaceChild(0, updated));
		checkEditorDocument(next);
		this.#record(Object.freeze({ doc: next, note: noteText, parentId: 'book-b' }));
	}

	async undo(): Promise<boolean> {
		if (!this.canUndo) {
			return false;
		}
		const entry = this.#undo.pop();
		if (entry) {
			this.#draft = entry.before;
		} else {
			const parent = this.#parent;
			if (parent === null) {
				return false;
			}
			this.#navigating = true;
			try {
				const catalog = await this.port.catalog(parent);
				if (
					catalog.point !== parent ||
					catalog.revision !== this.#storedRevision ||
					catalog.savedPoint !== this.#storedPoint
				) {
					throw new Error('The saved history changed before Undo');
				}
				const { draft } = await loadChapter(this.port, catalog);
				this.#draft = draft;
				this.#items = catalog.items;
				this.#point = catalog.point;
				this.#parent = catalog.parent;
			} finally {
				this.#navigating = false;
			}
		}
		this.#workingRevision++;
		this.onChange();
		return true;
	}

	async preview(
		point: number,
		observation?: ChapterLoadObservation,
	): Promise<{ doc: Node; point: number; readMs: number }> {
		const start = performance.now();
		const catalog = await this.port.catalog(point);
		if (observation) {
			observation.catalog = { result: catalog, invokeMs: performance.now() - start };
		}
		if (catalog.point !== point) {
			throw new Error('Preview did not return the requested history point');
		}
		const { draft } = await loadChapter(this.port, catalog, observation);
		return { doc: draft.doc, point, readMs: performance.now() - start };
	}

	async save(options: SaveOptions): Promise<void> {
		if (this.#busy || this.#navigating) {
			throw new Error('Wait for the current fixture operation');
		}
		const start = performance.now();
		const captured = this.#draft;
		const revision = this.#workingRevision;
		const selecting = this.#point !== this.#storedPoint;
		const action = selecting
			? Object.freeze({ kind: 'select' as const, point: this.#point })
			: this.#captureAppend(captured);
		if (!action) {
			this.#storedWorkingRevision = revision;
			this.onChange();
			return;
		}
		const request = Object.freeze({
			expectedRevision: this.#storedRevision,
			expectedPoint: this.#storedPoint,
			action,
		});
		const captureMs = performance.now() - start;
		this.#busy = true;
		try {
			this.onChange();
			const dispatched = performance.now();
			const receipt = await this.port.save(request, options);
			const roundTripMs = performance.now() - dispatched;
			checkReceipt(receipt, request);
			this.#lastSave = Object.freeze({
				...receipt,
				captureMs,
				roundTripMs,
				bridgeOverheadMs: Math.max(0, roundTripMs - receipt.nativeMs),
			});
			this.#storedDraft = captured;
			this.#storedWorkingRevision = revision;
			this.#storedRevision = receipt.revision;
			this.#storedPoint = receipt.point;
			this.#point = receipt.point;
			this.#parent = receipt.parent;
			this.#undo = this.#undo.filter((entry) => entry.revision > revision);
		} finally {
			this.#busy = false;
			this.onChange();
		}
	}

	#captureAppend(captured: Draft) {
		const stored = this.#storedDraft;
		const chapter = captured.doc.eq(stored.doc)
			? undefined
			: bounded(encodeMarkedContent(captured.doc));
		const note = captured.note === stored.note ? undefined : captured.note;
		const moveTo = captured.parentId === stored.parentId ? undefined : captured.parentId;
		if (chapter === undefined && note === undefined && moveTo === undefined) {
			return undefined;
		}
		return Object.freeze({ kind: 'append' as const, chapter, note, moveTo });
	}

	#checkEditing(): void {
		if (this.#navigating || this.#point !== this.#storedPoint) {
			throw new Error('Save the selected parent before editing from it in this fixture');
		}
	}

	#record(draft: Draft): void {
		this.#workingRevision++;
		this.#undo.push({ revision: this.#workingRevision, before: this.#draft });
		this.#draft = draft;
		this.onChange();
	}
}
