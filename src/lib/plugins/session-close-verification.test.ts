import { describe, expect, it, vi } from 'vitest';
import { startCloseVerification } from './session-close-verification';
import type { WorkspaceDiscardFence } from '$lib/editor/state/workspace-discard-fence.svelte';

const owner = { service: 'a'.repeat(32), document: 'b'.repeat(32) };
const tag = {
	owner,
	request: 'c'.repeat(32),
	attempt: 'd'.repeat(32),
	fence: 'e'.repeat(32),
	generation: '0',
};

function state(
	outcome: 'awaiting' | 'cancelled',
	starts = false,
	release = outcome === 'cancelled' ? tag : null,
	fenced = false,
) {
	return JSON.stringify({
		version: 1,
		body: {
			kind: 'state',
			state: {
				owner,
				generation: starts ? '4' : '0',
				fenced,
				release,
				managedStartsAllowed: starts,
				nativeFinalizationPending: false,
				close: {
					tag,
					outcome,
					phase: outcome === 'awaiting' ? 'awaiting-document-decision' : 'open',
					acceptedGeneration: null,
					attempt: null,
					quit: false,
					reopen: false,
					host: 'not-requested',
					drain: 'not-requested',
					destroyed: false,
					failure: null,
					unfinishedTermination: false,
				},
			},
		},
	});
}

function fixture(replies: (string | Error)[], discardFence?: WorkspaceDiscardFence) {
	const lifetime = new AbortController();
	const operations: unknown[] = [];
	const settled = Promise.withResolvers<void>();
	let next = Promise.withResolvers<void>();
	const handle = { settled: settled.promise, observeForResume: vi.fn(() => 4), resume: vi.fn() };
	const prepare = vi.fn(() => handle);
	const publish = vi.fn();
	const controls = startCloseVerification({
		owner,
		signal: lifetime.signal,
		prepare,
		discardFence,
		publish,
		invoke: async (raw) => {
			operations.push(JSON.parse(raw).operation);
			const result = replies.shift();
			if (result instanceof Error) {
				throw result;
			}
			return result;
		},
		wait: () => next.promise,
	});
	return {
		...controls,
		lifetime,
		settled,
		operations,
		prepare,
		publish,
		handle,
		advance() {
			const waiting = next;
			next = Promise.withResolvers<void>();
			waiting.resolve();
		},
	};
}

function discardFixture(replies: (string | Error)[]) {
	const captured =
		Promise.withResolvers<Awaited<ReturnType<WorkspaceDiscardFence['confirmDiscard']>>>();
	let confirmed = false;
	const fence = {
		get confirmed() {
			return confirmed;
		},
		confirmDiscard: vi.fn(() => {
			confirmed = true;
			return captured.promise;
		}),
	};
	return {
		...fixture([state('awaiting'), state('awaiting'), state('awaiting'), ...replies], fence),
		fence,
		captured,
	};
}

describe('verification-only Discard', () => {
	const fenced = state('awaiting', false, null, true);
	const request = { kind: 'fenced', tag, generation: tag.generation };

	async function ready(f: ReturnType<typeof discardFixture>) {
		await vi.waitFor(() => expect(f.publish).toHaveBeenLastCalledWith('preparing'));
		f.confirmDiscard();
		expect(f.fence.confirmed).toBe(false);
		f.settled.resolve();
		await Promise.resolve();
		f.advance();
		await vi.waitFor(() => expect(f.publish).toHaveBeenLastCalledWith('ready'));
		expect(f.fence.confirmed).toBe(false);
		f.confirmDiscard();
		expect(f.fence.confirmed).toBe(true);
		f.confirmDiscard();
		f.cancel();
		f.advance();
		await vi.waitFor(() => expect(f.operations).toHaveLength(3));
		expect(f.fence.confirmDiscard).toHaveBeenCalledTimes(1);
	}

	it('latches synchronously and waits for capture, then verifies retained Awaiting without accepting', async () => {
		const f = discardFixture([fenced, fenced]);
		await ready(f);
		expect(f.operations).toEqual([{ kind: 'read' }, { kind: 'read' }, { kind: 'read' }]);
		f.captured.resolve({ views: [], buffers: [] });
		await vi.waitFor(() => expect(f.publish).toHaveBeenLastCalledWith('fenced-awaiting'));
		expect(f.operations.slice(3)).toEqual([request, { kind: 'read' }]);
		expect(f.handle.resume).not.toHaveBeenCalled();
		f.lifetime.abort();
	});

	it.each([
		['lost mutation reply despite a retained fence', new Error('lost reply'), fenced],
		['refused mutation', new Error('refused'), state('awaiting')],
		['mismatched retained binding', fenced, fenced.replace(tag.attempt, 'f'.repeat(32))],
		[
			'unexpected accepted outcome',
			fenced,
			fenced.replace('"outcome":"awaiting"', '"outcome":"accepted"'),
		],
	])('keeps the cutoff held on %s', async (_reason, reply, read) => {
		const f = discardFixture([reply, read]);
		await ready(f);
		f.captured.resolve({ views: [], buffers: [] });
		await vi.waitFor(() => expect(f.operations).toHaveLength(5));
		await vi.waitFor(() => expect(f.publish).toHaveBeenLastCalledWith('unavailable'));
		f.cancel();
		f.confirmDiscard();
		expect(f.operations.slice(3)).toEqual([request, { kind: 'read' }]);
		expect(f.fence.confirmed).toBe(true);
		expect(f.fence.confirmDiscard).toHaveBeenCalledTimes(1);
		expect(f.handle.resume).not.toHaveBeenCalled();
		f.lifetime.abort();
	});

	it('still permits the existing Cancel release before local confirmation', async () => {
		const confirmDiscard = vi.fn();
		const fence = { confirmed: false, confirmDiscard };
		const f = fixture(
			[state('awaiting'), state('awaiting'), state('cancelled'), state('cancelled', true)],
			fence,
		);
		await vi.waitFor(() => expect(f.publish).toHaveBeenLastCalledWith('preparing'));
		f.cancel();
		f.advance();
		await vi.waitFor(() => expect(f.publish).toHaveBeenLastCalledWith('idle'));
		expect(confirmDiscard).not.toHaveBeenCalled();
		expect(f.handle.resume).toHaveBeenCalledExactlyOnceWith(4);
		f.lifetime.abort();
	});

	it('reads retained state without submitting fenced if local capture fails', async () => {
		const f = discardFixture([state('awaiting')]);
		await ready(f);
		f.captured.reject(new Error('capture failed'));
		await vi.waitFor(() => expect(f.operations).toHaveLength(4));
		expect(f.operations[3]).toEqual({ kind: 'read' });
		expect(f.publish).toHaveBeenLastCalledWith('unavailable');
		expect(f.fence.confirmed).toBe(true);
		expect(f.handle.resume).not.toHaveBeenCalled();
		f.lifetime.abort();
	});
});

describe('verification-only Close/Cancel', () => {
	it('reuses preparation and recovers lost replies before resuming the same handle', async () => {
		const f = fixture([
			state('awaiting'),
			state('awaiting'),
			new Error('lost Cancel'),
			state('cancelled'),
			new Error('lost resumeReady'),
			state('cancelled', true),
		]);
		await vi.waitFor(() => expect(f.publish).toHaveBeenCalledWith('preparing'));
		f.cancel();
		f.advance();
		await vi.waitFor(() => expect(f.publish).toHaveBeenCalledWith('idle'));
		expect(f.prepare).toHaveBeenCalledTimes(1);
		expect(f.handle.observeForResume).toHaveBeenCalledTimes(2);
		expect(f.handle.resume).toHaveBeenCalledExactlyOnceWith(4);
		expect(f.operations).toEqual([
			{ kind: 'read' },
			{ kind: 'read' },
			{ kind: 'cancel', tag },
			{ kind: 'read' },
			{ kind: 'resumeReady', tag, generation: '4' },
			{ kind: 'read' },
		]);
		f.lifetime.abort();
		f.advance();
	});

	it('does not resume on Cancelled without the exact release', async () => {
		const f = fixture([state('awaiting'), state('awaiting'), state('cancelled', false, null)]);
		await vi.waitFor(() => expect(f.publish).toHaveBeenCalledWith('preparing'));
		f.cancel();
		f.advance();
		await vi.waitFor(() => expect(f.publish).toHaveBeenCalledWith('unavailable'));
		expect(f.handle.resume).not.toHaveBeenCalled();
		expect(f.handle.observeForResume).not.toHaveBeenCalled();
		f.lifetime.abort();
	});
});
