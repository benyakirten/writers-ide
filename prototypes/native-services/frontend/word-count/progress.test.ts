import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { encoder } from '../capture/wire';
import { marker, trackProgress } from './progress';

const session = 'a'.repeat(32);
const read = { phase: 'read', pass: 8, ordinal: 100 } as const;
const empty = { pass: null, ordinal: null };

beforeEach(() => {
	vi.useFakeTimers();
});
afterEach(() => {
	vi.useRealTimers();
});

it('encodes only bounded role-specific progress fields', () => {
	const message = marker(session, 'consumer', 64, read);
	expect(encoder.encode(message).length).toBeLessThanOrEqual(256);
	expect(JSON.parse(message)).toEqual({ v: 1, session, progress: { step: 64, ...read } });
	expect(() => marker('bad', 'consumer', 1, read)).toThrow();
	for (const n of [0, 1.5, 101, NaN, Infinity]) {
		expect(() => marker(session, 'consumer', n, read)).toThrow();
		expect(() => marker(session, 'consumer', 1, { ...read, ordinal: n })).toThrow();
	}
	expect(() => marker(session, 'consumer', 65, read)).toThrow();
	expect(() => marker(session, 'consumer', 1, { ...read, ordinal: null })).toThrow();
	expect(() => marker(session, 'consumer', 1, { ...read, pass: null })).toThrow();
	for (const phase of ['checkpoint', 'setup', 'dispose', 'receipt'] as const) {
		const role = phase === 'checkpoint' ? 'editor' : 'consumer';
		expect(marker(session, role, 1, { phase, pass: 1, ordinal: null })).toBeTruthy();
		expect(() => marker(session, role, 1, { ...read, phase })).toThrow();
		for (const pass of [null, 0, 1.5, 9]) {
			expect(() => marker(session, role, 1, { phase, pass, ordinal: null })).toThrow();
		}
	}
	for (const role of ['consumer', 'editor', 'probe'] as const) {
		expect(() => marker(session, role, 1, { phase: 'report', pass: 1, ordinal: null })).toThrow();
		expect(() => marker(session, role, 1, { phase: 'report', pass: null, ordinal: 1 })).toThrow();
	}
	expect(() => marker(session, 'editor', 1, read)).toThrow();
	expect(() => marker(session, 'probe', 1, { phase: 'bind', ...empty })).toThrow();
	expect(() => marker(session, 'consumer', 1, { phase: 'start', ...empty })).toThrow();
});

it('times each wait independently and freezes the first unmarked failure', async () => {
	const send = vi.fn(async (_raw: string) => null);
	const tracker = trackProgress(session, 'consumer', send);
	tracker.begin('read', 1, 1);
	await vi.advanceTimersByTimeAsync(999);
	tracker.begin('read', 1, 2);
	await vi.advanceTimersByTimeAsync(999);
	expect(send).not.toHaveBeenCalled();
	await vi.advanceTimersByTimeAsync(1);
	expect(send).toHaveBeenCalledOnce();
	await vi.advanceTimersByTimeAsync(5000);
	tracker.begin('read', 1, 3);
	tracker.fail();
	tracker.begin('dispose', 1);
	tracker.fail();
	await vi.advanceTimersByTimeAsync(1000);
	expect(send.mock.calls.map(([raw]) => JSON.parse(raw).progress)).toEqual([
		{ step: 1, phase: 'read', pass: 1, ordinal: 2 },
		{ step: 2, phase: 'read', pass: 1, ordinal: 3 },
	]);
});

it('does not queue or retry uncertain markers', async () => {
	const pending = Promise.withResolvers<null>();
	const send = vi.fn(() => pending.promise);
	const tracker = trackProgress(session, 'editor', send);
	tracker.begin('start');
	await vi.advanceTimersByTimeAsync(1000);
	tracker.begin('frame');
	await vi.advanceTimersByTimeAsync(1000);
	tracker.fail();
	pending.reject(new Error('lost'));
	await vi.advanceTimersByTimeAsync(5000);
	expect(send).toHaveBeenCalledOnce();
});

it('drops a later timer if the previous marker is rejected', async () => {
	const pending = Promise.withResolvers<null>();
	const send = vi.fn(() => pending.promise);
	const tracker = trackProgress(session, 'editor', send);
	tracker.begin('start');
	await vi.advanceTimersByTimeAsync(1000);
	tracker.begin('frame');
	pending.reject(new Error('lost'));
	await vi.advanceTimersByTimeAsync(1000);
	tracker.fail();
	expect(send).toHaveBeenCalledOnce();
});

it('cancels completed waits and caps consecutive steps at 64 per document', async () => {
	const send = vi.fn(async (_raw: string) => null);
	const tracker = trackProgress(session, 'editor', send);
	tracker.begin('bind');
	tracker.end();
	await vi.advanceTimersByTimeAsync(1000);
	expect(send).not.toHaveBeenCalled();
	for (let i = 0; i < 65; i++) {
		tracker.begin('checkpoint', 4);
		await vi.advanceTimersByTimeAsync(1000);
	}
	tracker.fail();
	expect(send).toHaveBeenCalledTimes(64);
	for (const [index, [raw]] of send.mock.calls.entries()) {
		expect(JSON.parse(raw).progress).toEqual({
			step: index + 1,
			phase: 'checkpoint',
			pass: 4,
			ordinal: null,
		});
	}
});
