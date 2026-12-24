import type { Node } from 'prosemirror-model';
import { EditorState } from 'prosemirror-state';
import type {
	AuthoredSelection,
	ProjectNote,
} from '../../../e2e/fixtures/word-processing/authored-project-history';
import {
	decodeMarkedContent,
	encodeMarkedContent,
	markerSchema,
} from '../../../e2e/fixtures/word-processing/layout-marker-model';

export type AuthoredState = Readonly<{
	doc: Node;
	secondChapter: string;
	notes: readonly ProjectNote[];
	selection: AuthoredSelection;
}>;

type Point = Readonly<{
	key: string;
	parent: number | null;
	state: AuthoredState;
	undoSelection: AuthoredSelection | null;
}>;

type WirePoint = {
	key: string;
	parent: number | null;
	chapter: string;
	secondChapter: string;
	note: string | null;
	selection: AuthoredSelection;
	undoSelection: AuthoredSelection | null;
};

const MAX_POINTS = 16;
const MAX_HISTORY_BYTES = 256 * 1024;
const encoder = new TextEncoder();
export const NOTE_ID = 'research-1';

export function isShareId(value: unknown): value is string {
	return (
		typeof value === 'string' &&
		/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(value)
	);
}

export function checkNoteLink(doc: Node, hasNote: boolean): void {
	let linked = false;
	function visit(node: Node): boolean {
		if (!linked) {
			const link = markerSchema.marks.link.isInSet(node.marks);
			linked = link?.attrs.href === `#${NOTE_ID}`;
		}
		return !linked;
	}
	doc.descendants(visit);
	if (linked !== hasNote) {
		throw new Error('The authored chapter link does not match the research note reference');
	}
}

function checkSize(history: string): void {
	if (history.length > MAX_HISTORY_BYTES || encoder.encode(history).length > MAX_HISTORY_BYTES) {
		throw new Error('Project history exceeds the fixture byte limit');
	}
}

function readSelection(doc: Node, selection: AuthoredSelection | undefined): AuthoredSelection {
	function isEndpoint(pos: number): boolean {
		if (!Number.isInteger(pos) || pos < 0 || pos > doc.content.size) {
			return false;
		}
		const resolved = doc.resolve(pos);
		return resolved.depth === 2 && resolved.parent.isTextblock;
	}
	if (!selection || !isEndpoint(selection.anchor) || !isEndpoint(selection.head)) {
		throw new Error('Invalid authored history selection');
	}
	return Object.freeze({ anchor: selection.anchor, head: selection.head });
}

function readPoint(value: unknown, index: number, previous: readonly Point[]): Point {
	const point = value as Partial<WirePoint> | null;
	const parent = point?.parent;
	if (
		!point ||
		!isShareId(point.key) ||
		(index === 0
			? parent !== null || point.undoSelection !== null
			: typeof parent !== 'number' || !Number.isInteger(parent) || parent < 0 || parent >= index) ||
		typeof point.chapter !== 'string' ||
		typeof point.secondChapter !== 'string' ||
		(point.note !== null && typeof point.note !== 'string')
	) {
		throw new Error('Invalid project history point or parent');
	}
	const doc = decodeMarkedContent(point.chapter);
	checkNoteLink(doc, point.note !== null);
	const notes = point.note === null ? [] : [Object.freeze({ id: NOTE_ID, text: point.note })];
	const selection = readSelection(doc, point.selection);
	const undoSelection =
		typeof parent === 'number'
			? readSelection(previous[parent].state.doc, point.undoSelection ?? undefined)
			: null;
	const state = Object.freeze({
		doc,
		secondChapter: point.secondChapter,
		notes: Object.freeze(notes),
		selection,
	});
	return Object.freeze({ key: point.key, parent: parent ?? null, state, undoSelection });
}

export class ProjectSessionHistory {
	readonly #points: Point[];
	#active: number;
	#current: AuthoredState;

	private constructor(
		readonly projectId: string,
		points: Point[],
		active: number,
	) {
		this.#points = points;
		this.#active = active;
		this.#current = points[active].state;
	}

	static open(
		doc: Node,
		secondChapter: string,
		notes: readonly ProjectNote[],
		history: string | undefined,
	) {
		if (history === undefined) {
			const { selection } = EditorState.create({ doc });
			const state = Object.freeze({
				doc,
				secondChapter,
				notes,
				selection: readSelection(doc, selection),
			});
			const root = { key: crypto.randomUUID(), parent: null, state, undoSelection: null };
			return new ProjectSessionHistory(crypto.randomUUID(), [root], 0);
		}
		if (typeof history !== 'string') {
			throw new Error('Invalid project history payload');
		}
		checkSize(history);
		const value = JSON.parse(history) as {
			version?: unknown;
			projectId?: unknown;
			active?: unknown;
			nodes?: unknown;
		} | null;
		const active = value?.active;
		if (
			value?.version !== 3 ||
			!isShareId(value.projectId) ||
			!Array.isArray(value.nodes) ||
			value.nodes.length < 1 ||
			value.nodes.length > MAX_POINTS ||
			typeof active !== 'number' ||
			!Number.isInteger(active) ||
			active < 0 ||
			active >= value.nodes.length
		) {
			throw new Error('Invalid project history shape or active point');
		}
		const points: Point[] = [];
		const keys = new Set<string>();
		for (const [index, node] of value.nodes.entries()) {
			const point = readPoint(node, index, points);
			if (keys.has(point.key)) {
				throw new Error('Duplicate project history ID');
			}
			keys.add(point.key);
			points.push(point);
		}
		const current = points[active].state;
		if (
			!current.doc.eq(doc) ||
			current.secondChapter !== secondChapter ||
			current.notes[0]?.text !== notes[0]?.text
		) {
			throw new Error('Active history point does not match the stored chapters and note');
		}
		return new ProjectSessionHistory(value.projectId, points, active);
	}

	get current(): AuthoredState {
		return this.#current;
	}

	get active(): number {
		return this.#active;
	}

	get activeKey(): string {
		return this.#points[this.#active].key;
	}

	baseOnActivePath(key: string, savedCount: number): AuthoredState {
		const id = this.#points.findIndex((point) => point.key === key);
		if (id < 0 || id >= savedCount) {
			throw new Error('The saved starting point is not available in this project');
		}
		let cursor: number | null = this.#active;
		while (cursor !== null) {
			const point: Point = this.#points[cursor];
			if (cursor === id) {
				return point.state;
			}
			cursor = point.parent;
		}
		throw new Error('The saved starting point is not on the active path');
	}

	get count(): number {
		return this.#points.length;
	}

	get undoDepth(): number {
		let depth = 0;
		let parent = this.#points[this.#active].parent;
		while (parent !== null) {
			depth++;
			parent = this.#points[parent].parent;
		}
		return depth;
	}

	get redoDepth(): number {
		let depth = 0;
		let next = this.#onlyChild(this.#active);
		while (next !== undefined) {
			depth++;
			next = this.#onlyChild(next);
		}
		return depth;
	}

	read(id: number): AuthoredState {
		if (!Number.isInteger(id) || id < 0 || id >= this.count) {
			throw new RangeError('Unknown history point');
		}
		return this.#points[id].state;
	}

	append(state: AuthoredState, undoSelection: AuthoredSelection): void {
		if (this.count === MAX_POINTS) {
			throw new Error('Project history has reached the fixture point limit');
		}
		const id = this.count;
		this.#points.push({ key: crypto.randomUUID(), parent: this.#active, state, undoSelection });
		this.select(id);
	}

	undo(): void {
		const { parent, undoSelection } = this.#points[this.#active];
		if (parent !== null && undoSelection !== null) {
			this.select(parent);
			this.#current = Object.freeze({ ...this.#current, selection: undoSelection });
		}
	}

	redo(): void {
		const next = this.#onlyChild(this.#active);
		if (next !== undefined) {
			this.select(next);
		}
	}

	select(id: number): boolean {
		if (!Number.isInteger(id) || id < 0 || id >= this.count || id === this.#active) {
			return false;
		}
		this.#active = id;
		this.#current = this.#points[id].state;
		return true;
	}

	capture(): string {
		const nodes: WirePoint[] = this.#points.map(({ key, parent, state, undoSelection }) => {
			const { doc, notes, selection } = state;
			return {
				key,
				parent,
				chapter: encodeMarkedContent(doc),
				secondChapter: state.secondChapter,
				note: notes[0]?.text ?? null,
				selection,
				undoSelection,
			};
		});
		const history = JSON.stringify({
			version: 3,
			projectId: this.projectId,
			active: this.#active,
			nodes,
		});
		checkSize(history);
		return history;
	}

	#onlyChild(id: number): number | undefined {
		let child: number | undefined;
		for (const [index, point] of this.#points.entries()) {
			if (point.parent === id) {
				if (child !== undefined) {
					return undefined;
				}
				child = index;
			}
		}
		return child;
	}
}
