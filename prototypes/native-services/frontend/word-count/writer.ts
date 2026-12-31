import type { CaptureState } from '../../../../src/lib/editor/local-project/capture-state';
import type { FixtureWriter } from '../../../../src/lib/editor/local-project/workspace-operations';
import type {
	HistoryVisit,
	ProjectOutline,
} from '../../../../src/lib/editor/local-project/project';
import { check, fields, id, raw, wait } from '../capture/wire';

export interface WriterTransport {
	(message: string): Promise<unknown>;
}

function commit(value: unknown) {
	check(typeof value === 'string' && /^[0-9a-f]{40}$/.test(value));
	return value;
}

function outline(value: unknown, opening = false): ProjectOutline {
	// Only open returns the published commit. Navigation returns the active revision alone.
	const data = fields(
		value,
		'commit',
		'title',
		'chapters',
		...(opening ? ['publishedCommit'] : []),
	);
	check(data.title === 'Manuscript');
	check(Array.isArray(data.chapters) && data.chapters.length > 0 && data.chapters.length <= 101);
	const ids = new Set<string>();
	const chapters = data.chapters.map((chapter) => {
		const entry = fields(chapter, 'id', 'title');
		const key = id(entry.id);
		check(!ids.has(key) && typeof entry.title === 'string' && !!entry.title.trim());
		ids.add(key);
		return { id: key, title: entry.title };
	});
	return {
		commit: commit(data.commit),
		publishedCommit: opening ? commit(data.publishedCommit) : undefined,
		title: data.title,
		chapters,
	};
}

function visit(value: unknown, loaded: readonly string[]): HistoryVisit {
	const hasCaret = value != null && Object.hasOwn(value, 'caret');
	const data = fields(value, 'current', 'changed', 'bodies', ...(hasCaret ? ['caret'] : []));
	const current = outline(data.current);
	check(Array.isArray(data.changed));
	const changed = data.changed.map(id);
	const expected = loaded.filter(
		(key) => changed.includes(key) && current.chapters.some((c) => c.id === key),
	);
	const replacements = fields(data.bodies, ...expected);
	const bodies: Record<string, string> = {};
	for (const key of expected) {
		const text = replacements[key];
		check(typeof text === 'string');
		bodies[key] = text;
	}
	if (!hasCaret) {
		return { current, changed, bodies };
	}
	check(typeof data.caret === 'object' && data.caret !== null);
	const keys = ['before', 'after'].filter((key) => Object.hasOwn(data.caret!, key));
	const edges = fields(data.caret, ...keys);
	function endpoint(key: string) {
		if (!keys.includes(key)) {
			return;
		}
		const edge = fields(edges[key], 'chapter', 'block', 'offset', 'affinity');
		const { block, offset, affinity } = edge;
		check(typeof block === 'number' && Number.isSafeInteger(block) && block >= 0);
		check(typeof offset === 'number' && Number.isSafeInteger(offset) && offset >= 0);
		check(affinity === 'before' || affinity === 'after');
		return { chapter: id(edge.chapter), block, offset, affinity } as const;
	}
	return {
		current,
		changed,
		bodies,
		caret: { before: endpoint('before'), after: endpoint('after') },
	};
}

export function createWriter(session: string, send: WriterTransport) {
	id(session);
	let operation = 0n;
	let positionId: string | undefined;
	let initial: string | undefined;
	let state: CaptureState | undefined;
	let closed = false;
	let loads = 0;

	async function call(op: string, args: object = {}) {
		check(!closed && operation < 0xffffffffffffffffn);
		operation++;
		const message = raw(
			{ session, operationId: String(operation), op, ...args },
			op === 'record' ? 65536 : 4096,
		);
		const response = await wait(performance.now() + 30_000, () => send(message));
		const reply = fields(response, 'v', 'result');
		check(reply.v === 1);
		return reply.result;
	}

	const writer: FixtureWriter = {
		async openProject() {
			check(operation === 0n);
			const result = await call('open');
			const data = fields(result, 'positionId', 'outline', 'initialChapterId');
			const project = outline(data.outline, true);
			initial = id(data.initialChapterId);
			check(project.chapters.some(({ id }) => id === initial));
			positionId = id(data.positionId);
			return project;
		},
		initialChapterId: () => id(initial),
		observe(capture) {
			check(!state && !closed);
			state = capture;
		},
		async readChapter(chapterId) {
			loads++;
			const result = await call('chapter', { positionId: id(positionId), chapterId });
			const { document } = fields(result, 'document');
			check(typeof document === 'string');
			return document;
		},
		async recordProjectHistory({ baseCommit, chapters, bodies, retiredChapterIds }, caret) {
			const edits = Array.from(bodies, ([id, doc]) => ({
				id,
				document: JSON.stringify(doc.toJSON()),
			}));
			const result = await call('record', {
				positionId: id(positionId),
				baseCommit,
				chapters,
				edits,
				retiredChapterIds,
				caret,
			});
			const data = fields(result, 'positionId', 'revision');
			const revision = fields(data.revision, 'commit', 'parent');
			const parent = revision.parent === null ? null : commit(revision.parent);
			const next = commit(revision.commit);
			check(positionId !== data.positionId);
			positionId = id(data.positionId);
			return { commit: next, parent };
		},
		async moveProjectHistory(baseCommit, direction, loaded) {
			const result = await call('move', {
				positionId: id(positionId),
				baseCommit,
				direction,
				loaded,
			});
			const data = fields(result, 'positionId', 'visit');
			if (data.visit === null) {
				check(positionId === data.positionId);
				return null;
			}
			const next = visit(data.visit, loaded);
			check(positionId !== data.positionId);
			positionId = id(data.positionId);
			return next;
		},
		async closeProject() {
			state?.stop();
			const result = await call('close');
			closed = true;
			check(result === null);
		},
	};

	function opening() {
		check(!!state && !state.signal.aborted);
		return { state, positionId: id(positionId), signal: state.signal };
	}
	return { writer, opening, loads: () => loads };
}
