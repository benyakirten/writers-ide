import type { Node } from 'prosemirror-model';
import { sameOutline, type Chapter, type ProjectOutline } from './project';

type Mode = 'live' | 'recorded';
type Position = { commit: string; generation: number };
type Capture = Position & {
	sequence?: number;
	outline?: readonly Chapter[];
	edits?: { id: string; document: string }[];
	retired?: string[];
};

interface Order {
	<T>(run: () => Promise<T>): Promise<T>;
}

export interface CaptureProbe {
	request(mode: Mode): Promise<Capture>;
	status(): { sequence: number; submitted: number; serialized: number };
}

interface BrowserFixture {
	connect(probe: CaptureProbe): void;
	pin(position: Position): Promise<void>;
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

// The browser harness supplies the ordering check. There is no native capture route.
export function openCaptureFixture(project: ProjectOutline, order: Order) {
	const fixture = Reflect.get(window, '__writersIdeCaptureFixture') as BrowserFixture | undefined;
	if (!fixture) {
		return;
	}
	let confirmed = project.chapters;
	let outline = confirmed;
	let position = { commit: project.commit, generation: 0 };
	let sequence = 0;
	let submitted = 0;
	let serialized = 0;
	let unavailable = false;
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

	function confirm(through: number, commit: string, chapters: readonly Chapter[]) {
		position = { commit, generation: position.generation + 1 };
		confirmed = chapters;
		for (const [id, edit] of queued) {
			if (edit.sequence <= through) {
				queued.delete(id);
			}
		}
	}

	function visit(current: ProjectOutline) {
		confirm(sequence, current.commit, current.chapters);
		outline = confirmed;
		dirty = new Map();
		sequence++;
	}

	function freeze(mode: Mode) {
		if (unavailable) {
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
		const reason = unavailable ? 'Capture unavailable' : 'Capture interrupted';
		for (const controller of pending) {
			controller.abort(new Error(reason));
		}
	}

	const transport = fixture;
	async function request(mode: Mode): Promise<Capture> {
		if (unavailable || pending.size >= 2) {
			throw new Error('Capture unavailable');
		}
		const controller = new AbortController();
		const { signal } = controller;
		const cancelled = Promise.withResolvers<never>();
		signal.addEventListener('abort', () => cancelled.reject(signal.reason), { once: true });
		pending.add(controller);
		const deadline = window.setTimeout(
			() => controller.abort(new Error('Capture expired')),
			10_000,
		);

		async function pin() {
			signal.throwIfAborted();
			const frozen = freeze(mode);
			pinning = true;
			try {
				await Promise.race([transport.pin({ ...frozen.position }), cancelled.promise]);
				return frozen;
			} finally {
				pinning = false;
			}
		}

		try {
			const frozen = await Promise.race([order(pin), cancelled.promise]);
			signal.throwIfAborted();
			return serialize(frozen);
		} finally {
			window.clearTimeout(deadline);
			pending.delete(controller);
		}
	}

	function serialize(frozen: ReturnType<typeof freeze>): Capture {
		if (unavailable) {
			throw new Error('Capture unavailable');
		}
		if (!frozen.bodies) {
			return { ...frozen.position };
		}
		const edits = [];
		for (const [id, doc] of frozen.bodies) {
			const document = JSON.stringify(doc.toJSON());
			serialized++;
			edits.push({ id, document });
		}
		return {
			...frozen.position,
			sequence: frozen.sequence,
			outline: frozen.outline,
			retired: frozen.retired,
			edits,
		};
	}

	function stop() {
		unavailable = true;
		interrupt();
		queued.clear();
		dirty = new Map();
	}

	fixture.connect({ request, status: () => ({ sequence, submitted, serialized }) });
	return { accept, submit, confirm, visit, stop, interrupt };
}
