import type { EnablementClosePreparation } from './enablement-live';
import { object, type Owner } from './session-startup-client';

const UNAVAILABLE = 'Close verification unavailable';
const TOKEN = /^[a-f0-9]{32}$/;
const COUNTER = /^(0|[1-9][0-9]{0,18})$/;

type Tag = { owner: Owner; request: string; attempt: string; fence: string; generation: string };
type Operation =
	| { kind: 'read' }
	| { kind: 'cancel'; tag: Tag }
	| { kind: 'resumeReady'; tag: Tag; generation: string };
type State = {
	generation: string;
	starts: boolean;
	close: { tag: Tag; cancelled: boolean } | null;
	release: Tag | null;
};
export type CloseVerificationPhase = 'idle' | 'preparing' | 'ready' | 'cancelling' | 'unavailable';

function counter(value: unknown): string {
	if (typeof value !== 'string' || !COUNTER.test(value) || BigInt(value) > 9223372036854775807n) {
		throw new Error(UNAVAILABLE);
	}
	return value;
}

function requireOwner(value: unknown, owner: Owner): void {
	const row = object(value, ['service', 'document']);
	if (row.service !== owner.service || row.document !== owner.document) {
		throw new Error(UNAVAILABLE);
	}
}

function tag(value: unknown, owner: Owner): Tag {
	const row = object(value, ['owner', 'request', 'attempt', 'fence', 'generation']);
	requireOwner(row.owner, owner);
	const { request, attempt, fence } = row;
	if (
		typeof request !== 'string' ||
		!TOKEN.test(request) ||
		typeof attempt !== 'string' ||
		!TOKEN.test(attempt) ||
		typeof fence !== 'string' ||
		!TOKEN.test(fence)
	) {
		throw new Error(UNAVAILABLE);
	}
	return { owner, request, attempt, fence, generation: counter(row.generation) };
}

function sameTag(a: Tag | null, b: Tag): boolean {
	return (
		a !== null &&
		a.request === b.request &&
		a.attempt === b.attempt &&
		a.fence === b.fence &&
		a.generation === b.generation
	);
}

function readState(raw: unknown, owner: Owner): State {
	if (typeof raw !== 'string' || raw.length > 4096) {
		throw new Error(UNAVAILABLE);
	}
	const frame = object(JSON.parse(raw), ['version', 'body']);
	const body = object(frame.body, ['kind', 'state']);
	const row = object(body.state, [
		'owner',
		'generation',
		'close',
		'fenced',
		'release',
		'managedStartsAllowed',
		'nativeFinalizationPending',
	]);
	requireOwner(row.owner, owner);
	if (
		frame.version !== 1 ||
		body.kind !== 'state' ||
		row.fenced !== false ||
		row.nativeFinalizationPending !== false ||
		typeof row.managedStartsAllowed !== 'boolean'
	) {
		throw new Error(UNAVAILABLE);
	}
	let close: State['close'] = null;
	if (row.close !== null) {
		const status = object(row.close, [
			'tag',
			'outcome',
			'phase',
			'acceptedGeneration',
			'attempt',
			'quit',
			'reopen',
			'host',
			'drain',
			'destroyed',
			'failure',
			'unfinishedTermination',
		]);
		const awaiting = status.outcome === 'awaiting' && status.phase === 'awaiting-document-decision';
		const cancelled = status.outcome === 'cancelled' && status.phase === 'open';
		if (
			(!awaiting && !cancelled) ||
			status.destroyed !== false ||
			status.failure !== null ||
			status.acceptedGeneration !== null ||
			status.attempt !== null ||
			status.quit !== false ||
			status.reopen !== false ||
			status.host !== 'not-requested' ||
			status.drain !== 'not-requested' ||
			status.unfinishedTermination !== false
		) {
			throw new Error(UNAVAILABLE);
		}
		close = { tag: tag(status.tag, owner), cancelled };
	}
	const release = row.release === null ? null : tag(row.release, owner);
	return { generation: counter(row.generation), starts: row.managedStartsAllowed, close, release };
}

type Options = {
	owner: Owner;
	invoke: (raw: string) => Promise<unknown>;
	prepare: () => EnablementClosePreparation;
	publish: (phase: CloseVerificationPhase) => void;
	signal: AbortSignal;
	wait: () => Promise<void>;
};

// The route owns one loop. UI input only marks the current preparation; it never sends IPC.
export function startCloseVerification(options: Options): () => void {
	let active: {
		tag: Tag;
		handle: EnablementClosePreparation;
		cancel: boolean;
		settled: boolean;
		failed: boolean;
	} | null = null;
	let resumed: Tag | null = null;

	async function call(operation: Operation): Promise<State> {
		options.signal.throwIfAborted();
		const raw = JSON.stringify({ version: 1, owner: options.owner, operation });
		const result = await options.invoke(raw);
		options.signal.throwIfAborted();
		return readState(result, options.owner);
	}

	async function mutate(operation: Exclude<Operation, { kind: 'read' }>): Promise<State> {
		try {
			return await call(operation);
		} catch {
			return call({ kind: 'read' });
		}
	}

	function requireCancelled(state: State, current: Tag): void {
		if (
			!state.close?.cancelled ||
			!sameTag(state.close.tag, current) ||
			!sameTag(state.release, current)
		) {
			throw new Error(UNAVAILABLE);
		}
	}

	async function cancel(current: NonNullable<typeof active>): Promise<void> {
		options.publish('cancelling');
		const cancelled = await mutate({ kind: 'cancel', tag: current.tag });
		requireCancelled(cancelled, current.tag);
		while (!options.signal.aborted) {
			const observed = current.handle.observeForResume();
			const generation = String(observed);
			const ready = await mutate({ kind: 'resumeReady', tag: current.tag, generation });
			requireCancelled(ready, current.tag);
			if (!ready.starts || ready.generation !== generation) {
				throw new Error(UNAVAILABLE);
			}
			if (current.handle.observeForResume() !== observed) {
				continue;
			}
			current.handle.resume(observed);
			resumed = current.tag;
			active = null;
			options.publish('idle');
			return;
		}
	}

	function prepare(current: Tag): void {
		const handle = options.prepare();
		const retained = { tag: current, handle, cancel: false, settled: false, failed: false };
		active = retained;
		options.publish('preparing');
		void handle.settled.then(
			() => {
				retained.settled = true;
			},
			() => {
				retained.failed = true;
			},
		);
	}

	async function observe(): Promise<void> {
		while (!options.signal.aborted) {
			const state = await call({ kind: 'read' });
			if (state.close && !state.close.cancelled && !state.starts && state.release === null) {
				if (!active) {
					prepare(state.close.tag);
				}
				const current = active;
				if (!current || !sameTag(current.tag, state.close.tag)) {
					throw new Error(UNAVAILABLE);
				}
				if (current.cancel) {
					await cancel(current);
				} else if (current.failed) {
					throw new Error(UNAVAILABLE);
				} else if (current.settled) {
					options.publish('ready');
				}
			} else if (
				active ||
				!state.starts ||
				(state.close && (!resumed || !sameTag(state.close.tag, resumed)))
			) {
				throw new Error(UNAVAILABLE);
			}
			await options.wait();
		}
	}

	void observe().catch(() => {
		if (!options.signal.aborted) {
			options.publish('unavailable');
		}
	});
	return () => {
		if (active) {
			active.cancel = true;
		}
	};
}
