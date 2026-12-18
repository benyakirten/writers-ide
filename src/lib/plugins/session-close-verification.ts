import type {
	WorkspaceDiscardCapture,
	WorkspaceDiscardFence,
} from '$lib/editor/state/workspace-discard-fence.svelte';
import type { EnablementClosePreparation } from './enablement-live';
import { object, type Owner } from './session-startup-client';

const UNAVAILABLE = 'Close verification unavailable';
const TOKEN = /^[a-f0-9]{32}$/;
const COUNTER = /^(0|[1-9][0-9]{0,18})$/;

type Tag = { owner: Owner; request: string; attempt: string; fence: string; generation: string };
type Operation =
	| { kind: 'read' }
	| { kind: 'cancel'; tag: Tag }
	| { kind: 'fenced'; tag: Tag; generation: string }
	| { kind: 'resumeReady'; tag: Tag; generation: string };
type State = {
	generation: string;
	fenced: boolean;
	starts: boolean;
	close: { tag: Tag; cancelled: boolean } | null;
	release: Tag | null;
};
export type CloseVerificationPhase =
	| 'idle'
	| 'preparing'
	| 'ready'
	| 'cancelling'
	| 'confirming-discard'
	| 'fenced-awaiting'
	| 'unavailable';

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

function readState(raw: unknown, owner: Owner, allowFenced: boolean): State {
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
		typeof row.fenced !== 'boolean' ||
		(row.fenced && !allowFenced) ||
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
	return {
		generation: counter(row.generation),
		fenced: row.fenced,
		starts: row.managedStartsAllowed,
		close,
		release,
	};
}

type Options = {
	owner: Owner;
	invoke: (raw: string) => Promise<unknown>;
	prepare: () => EnablementClosePreparation;
	discardFence?: WorkspaceDiscardFence;
	publish: (phase: CloseVerificationPhase) => void;
	signal: AbortSignal;
	wait: () => Promise<void>;
};

// The route owns one IPC loop. Confirmation closes local admission in the click stack.
export function startCloseVerification(options: Options) {
	let active: {
		tag: Tag;
		handle: EnablementClosePreparation;
		cancel: boolean;
		settled: boolean;
		failed: boolean;
	} | null = null;
	let resumed: Tag | null = null;
	let ready = false;
	let capture: Promise<WorkspaceDiscardCapture> | null = null;

	async function call(operation: Operation): Promise<State> {
		options.signal.throwIfAborted();
		const raw = JSON.stringify({ version: 1, owner: options.owner, operation });
		const result = await options.invoke(raw);
		options.signal.throwIfAborted();
		return readState(result, options.owner, capture !== null);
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

	function requireFenced(state: State, current: Tag): void {
		if (
			!state.fenced ||
			state.starts ||
			state.release !== null ||
			state.generation !== current.generation ||
			!state.close ||
			state.close.cancelled ||
			!sameTag(state.close.tag, current)
		) {
			throw new Error(UNAVAILABLE);
		}
	}

	async function synchronizeDiscard(
		tag: Tag,
		captured: Promise<WorkspaceDiscardCapture>,
	): Promise<void> {
		try {
			await captured;
			// This slice binds the local capture to the existing native close generation.
			const reply = await call({ kind: 'fenced', tag, generation: tag.generation });
			requireFenced(reply, tag);
		} catch {
			options.signal.throwIfAborted();
			options.publish('unavailable');
			// A read can recover evidence, but never turns a refused or lost reply into success.
			const retained = await call({ kind: 'read' });
			requireFenced(retained, tag);
			return;
		}
		const retained = await call({ kind: 'read' });
		requireFenced(retained, tag);
		options.publish('fenced-awaiting');
	}

	async function observe(): Promise<void> {
		while (!options.signal.aborted) {
			const state = await call({ kind: 'read' });
			if (
				state.close &&
				!state.close.cancelled &&
				!state.fenced &&
				!state.starts &&
				state.release === null
			) {
				if (!active) {
					prepare(state.close.tag);
				}
				const current = active;
				if (
					!current ||
					!sameTag(current.tag, state.close.tag) ||
					(options.discardFence && state.generation !== current.tag.generation)
				) {
					throw new Error(UNAVAILABLE);
				}
				if (current.cancel) {
					ready = false;
					await cancel(current);
				} else if (capture) {
					await synchronizeDiscard(current.tag, capture);
					return;
				} else if (current.failed) {
					throw new Error(UNAVAILABLE);
				} else if (current.settled) {
					ready = true;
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
		ready = false;
		if (!options.signal.aborted) {
			options.publish('unavailable');
		}
	});
	return {
		cancel() {
			if (active && !capture) {
				active.cancel = true;
			}
		},
		confirmDiscard() {
			const fence = options.discardFence;
			if (!fence || !ready || !active || active.cancel || capture || options.signal.aborted) {
				return;
			}
			ready = false;
			capture = fence.confirmDiscard();
			void capture.catch(() => {});
			options.publish('confirming-discard');
		},
	};
}
