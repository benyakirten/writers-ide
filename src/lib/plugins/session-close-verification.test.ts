import { describe, expect, it, vi } from 'vitest';
import { startCloseVerification } from './session-close-verification';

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
) {
	return JSON.stringify({
		version: 1,
		body: {
			kind: 'state',
			state: {
				owner,
				generation: starts ? '4' : '0',
				fenced: false,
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

function fixture(replies: (string | Error)[]) {
	const lifetime = new AbortController();
	const operations: unknown[] = [];
	const settled = Promise.withResolvers<void>();
	let next = Promise.withResolvers<void>();
	const handle = { settled: settled.promise, observeForResume: vi.fn(() => 4), resume: vi.fn() };
	const prepare = vi.fn(() => handle);
	const publish = vi.fn();
	const cancel = startCloseVerification({
		owner,
		signal: lifetime.signal,
		prepare,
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
		cancel,
		lifetime,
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
