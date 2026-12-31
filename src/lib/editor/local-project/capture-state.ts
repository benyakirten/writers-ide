import type { Node } from 'prosemirror-model';
import { sameOutline, type Chapter, type ProjectOutline } from './project';

type Mode = 'live' | 'recorded';
type Position = { commit: string; generation: number };
export interface Order {
	<T>(run: () => Promise<T>): Promise<T>;
}

function sameBodies(left: ReadonlyMap<string, Node>, right: ReadonlyMap<string, Node>) {
	if (left.size !== right.size) {
		return false;
	}
	for (const [id, doc] of left) {
		if (!right.get(id)?.eq(doc)) {
			return false;
		}
	}
	return true;
}

export type CaptureChange =
	| 'accepted'
	| 'recording'
	| 'confirmed'
	| 'moving'
	| 'unchanged'
	| 'visited'
	| 'closing';
export type CaptureState = ReturnType<typeof createCaptureState>;
export type FrozenCapture = Awaited<ReturnType<CaptureState['request']>>;

export function createCaptureState(project: ProjectOutline, order: Order) {
	let observer: ((change: CaptureChange) => void) | undefined;
	function observe(listener: (change: CaptureChange) => void) {
		observer = listener;
		return () => {
			if (observer === listener) {
				observer = undefined;
			}
		};
	}
	function notify(change: CaptureChange) {
		observer?.(change);
	}
	let confirmed = project.chapters;
	let outline = confirmed;
	let position = { commit: project.commit, generation: 0 };
	let sequence = 0;
	let submitted = 0;
	const lifetime = new AbortController();
	const pending = new Set<AbortController>();
	let pinning = false;
	let dirty: ReadonlyMap<string, Node> = new Map();
	const queued = new Map<string, { sequence: number; doc: Node }>();

	function accept(chapters: readonly Chapter[], bodies: ReadonlyMap<string, Node>) {
		if (sameOutline(outline, chapters) && sameBodies(dirty, bodies)) {
			return;
		}
		sequence++;
		outline = chapters;
		dirty = bodies;
		notify('accepted');
	}

	function submit(bodies: ReadonlyMap<string, Node>, retired: readonly string[]) {
		if (pinning) {
			interrupt();
		}
		submitted = sequence;
		for (const [id, doc] of bodies) {
			queued.set(id, { sequence, doc });
		}
		for (const id of retired) {
			queued.delete(id);
		}
		dirty = new Map();
		return sequence;
	}

	function advance(through: number, commit: string, chapters: readonly Chapter[]) {
		position = { commit, generation: position.generation + 1 };
		confirmed = chapters;
		for (const [id, edit] of queued) {
			if (edit.sequence <= through) {
				queued.delete(id);
			}
		}
	}

	function confirm(through: number, commit: string, chapters: readonly Chapter[]) {
		advance(through, commit, chapters);
		notify('confirmed');
	}

	function visit(current: ProjectOutline) {
		advance(sequence, current.commit, current.chapters);
		outline = confirmed;
		dirty = new Map();
		sequence++;
		notify('visited');
	}

	function freeze(mode: Mode) {
		if (lifetime.signal.aborted) {
			throw new Error('Capture unavailable');
		}
		if (mode === 'recorded') {
			return { position };
		}
		// A later recording can already be queued behind this turn. Its bodies are
		// no longer dirty, but are not yet part of the confirmed Git revision.
		const bodies = new Map<string, Node>();
		const ids = new Set<string>();
		for (const { id } of outline) {
			ids.add(id);
			const doc = dirty.get(id) ?? queued.get(id)?.doc;
			if (doc) {
				bodies.set(id, doc);
			}
		}
		const removed = confirmed.filter(({ id }) => !ids.has(id));
		const retired = removed.map(({ id }) => id);
		const changed = !sameOutline(confirmed, outline);
		return { position, sequence, bodies, retired, outline: changed ? outline : undefined };
	}

	function interrupt() {
		const reason = lifetime.signal.aborted ? 'Capture unavailable' : 'Capture interrupted';
		for (const controller of pending) {
			controller.abort(new Error(reason));
		}
	}

	async function request(
		mode: Mode,
		pinPosition: (
			position: Position,
			sequence: number | undefined,
			signal: AbortSignal,
		) => Promise<void>,
	) {
		if (lifetime.signal.aborted || pending.size >= 2) {
			throw new Error('Capture unavailable');
		}
		const controller = new AbortController();
		const { signal } = controller;
		const cancelled = Promise.withResolvers<never>();
		signal.addEventListener('abort', () => cancelled.reject(signal.reason), { once: true });
		pending.add(controller);
		const deadline = setTimeout(() => controller.abort(new Error('Capture expired')), 10_000);

		async function pin() {
			signal.throwIfAborted();
			const frozen = freeze(mode);
			pinning = true;
			try {
				await Promise.race([
					pinPosition({ ...frozen.position }, frozen.sequence, signal),
					cancelled.promise,
				]);
				return frozen;
			} finally {
				pinning = false;
			}
		}

		try {
			const frozen = await Promise.race([order(pin), cancelled.promise]);
			signal.throwIfAborted();
			return frozen;
		} finally {
			clearTimeout(deadline);
			pending.delete(controller);
		}
	}

	function stop() {
		lifetime.abort();
		interrupt();
		queued.clear();
		dirty = new Map();
	}

	return {
		observe,
		transition: (change: 'recording' | 'moving' | 'unchanged' | 'closing') => notify(change),
		accept,
		submit,
		confirm,
		visit,
		stop,
		interrupt,
		request,
		signal: lifetime.signal,
		status: () => ({ sequence, submitted }),
	};
}
