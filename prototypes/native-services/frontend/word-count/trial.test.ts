import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { encoder, type Mode } from '../capture/wire';
import { createConsumer } from './consumer';
import type { Receive } from './control';
import { consumerTrial } from './trial-consumer';
import { trackProgress, type Progress } from './progress';
import { editorTrial } from './trial-display';
import {
	elapsed,
	notice,
	passSequence,
	report,
	scenario,
	sessionTrial,
	type Trial,
	type Workload,
} from './trial';

const token = (n: number) => n.toString(16).padStart(32, '0');
const session = token(500);
const ack = { v: 1, result: null };
const binary = (result: unknown) => encoder.encode(JSON.stringify({ v: 1, result })).buffer;
const cancellation = { v: 1, measure: 'cancel', ordinal: 2 };
const hint = { v: 1, deliveryId: token(1), modes: ['live', 'recorded'] };

beforeEach(() => {
	vi.useFakeTimers();
});
afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

it('separates ordinary and measured session shapes, notices and bounded reports', () => {
	const measurement = { v: 1, trial: 'active' };
	expect(sessionTrial({ session }, 'probe')).toBeUndefined();
	expect(sessionTrial({ session, measurement }, 'editor')).toBe('active');
	expect(sessionTrial({ session, round: 2, offer: {}, measurement }, 'consumer')).toBe('active');
	expect(
		sessionTrial({ session, measurement: { ...measurement, diagnostic: true } }, 'editor'),
	).toBe('active');
	const manuscript = { v: 2, workload: 'manuscript', trial: 'active' };
	for (const trial of ['idle', 'active', 'cancel']) {
		expect(sessionTrial({ session, measurement: { ...manuscript, trial } }, 'editor')).toBe(trial);
	}
	for (const invalid of [
		{ session, measurement: { ...manuscript, diagnostic: true } },
		{ session, measurement: { ...manuscript, v: 1 } },
		{ session, measurement: { ...manuscript, workload: 'small' } },
		{ session, measurement: { ...manuscript, trial: 'other' } },
		{ session, measurement: { ...measurement, v: 2 } },
		{ session, measurement: { ...measurement, diagnostic: false } },
		{ session, measurement: { ...measurement, diagnostic: 1 } },
		{ session, measurement: { ...measurement, diagnostic: true, extra: 1 } },
		{ session, measurement: { v: 1, trial: 'idle', diagnostic: true } },
		{ session, measurement: { v: 1, trial: 'cancel', diagnostic: true } },
		{ session: 'bad' },
		{ session, trial: 'idle' },
		{ session, measurement: { ...measurement, extra: 1 } },
		{ session, measurement: { v: 1, trial: 'other' } },
	]) {
		expect(() => sessionTrial(invalid, 'editor')).toThrow();
	}
	expect(notice(hint, 'consumer', 'active')).toBeUndefined();
	expect(notice(cancellation, 'consumer', 'cancel')).toBe(2);
	expect(() => notice(cancellation, 'editor', 'cancel')).toThrow();
	expect(() => notice(cancellation, 'consumer', 'active')).toThrow();
	expect(() => notice({ ...cancellation, session }, 'consumer', 'cancel')).toThrow();
	for (const ordinal of [1, 2.5, 101, '2']) {
		expect(() => notice({ ...cancellation, ordinal }, 'consumer', 'cancel')).toThrow();
	}
	expect(JSON.parse(report(session, {}))).toEqual({ v: 1, session, passed: true, metrics: {} });
	expect(JSON.parse(report(session, 'timeout'))).toEqual({
		v: 1,
		session,
		passed: false,
		reason: 'timeout',
	});
	expect(() => report(session, { text: 'é'.repeat(2048) })).toThrow();
	expect(elapsed(0, 0)).toBe(0);
	expect(elapsed(0, 75000)).toBe(75000000);
	expect(() => elapsed(0, 75001)).toThrow();
});

it('keeps up to two extra refreshes separate from the six required checkpoints', () => {
	const sequence = passSequence();
	expect(sequence.accept('live', 200, 100)).toBe(1);
	expect(sequence.accept('recorded', 200, 100)).toBe(2);
	expect(sequence.accept('live', 201, 1)).toBe(3);
	expect(sequence.accept('live', 201, 0)).toBeUndefined();
	expect(() => sequence.accept('live', 202, 1)).toThrow();
	expect(sequence.accept('recorded', 201, 1)).toBe(4);
	expect(sequence.accept('recorded', 201, 0)).toBeUndefined();
	expect(sequence.complete()).toBe(false);
	expect(sequence.accept('live', 202, 1)).toBe(5);
	expect(sequence.accept('recorded', 202, 1)).toBe(6);
	expect(sequence.complete()).toBe(true);
	expect(() => sequence.accept('live', 202, 0)).toThrow();
});

it('accepts early idle drain only once and rejects idle work', async () => {
	const editor = editorTrial('idle', vi.fn());
	expect(() => editor.command('drained')).toThrow();
	editor.command('start');
	expect(() => editor.command('start')).toThrow();
	editor.command('drained');
	expect(() => editor.command('drained')).toThrow();
	expect(() => editor.pin('live', 0)).toThrow();
	const host = await setup('idle');
	await expect(host.receive(hint)).rejects.toThrow();
	expect(await host.metrics.result()).toEqual({ passes: [], abortUs: null, rejectUs: null });
	expect(host.events).toEqual(['bind']);
});

it.each(['early', 'beforeApply', 'afterApply', 'invalid'])(
	'checks the first recorded receipt: %s',
	(order) => {
		let frame: FrameRequestCallback;
		vi.stubGlobal('requestAnimationFrame', (run: FrameRequestCallback) => {
			frame = run;
			return 1;
		});
		vi.stubGlobal('cancelAnimationFrame', vi.fn());
		const sample = editorTrial('active', vi.fn());
		sample.pin('live', 0);
		sample.receipt(200, true);
		sample.pin('recorded', session);
		sample.command('start');
		frame!(0);
		frame!(16.125);
		if (order === 'afterApply' || order === 'invalid') {
			sample.applied();
		}
		if (order === 'invalid') {
			expect(() => sample.receipt(200, true)).toThrow();
			return;
		}
		sample.receipt(200, order === 'early');
		expect(sample.metrics()).toEqual({
			staleOrder: order === 'early' ? 'none' : order,
			frames: [
				{ pass: 1, maxGapUs: null },
				{ pass: 2, maxGapUs: 16125 },
			],
		});
	},
);

async function setup(
	trial: Trial,
	held = 2,
	invalidDisposal = false,
	stall?: 'read' | 'receipt',
	tracker?: Progress,
	workload: Workload = 'small',
	fault?: 'profile' | 'order' | 'version' | 'edit' | 'paragraph' | 'format',
) {
	const metrics = consumerTrial(trial, tracker, workload);
	const totals: number[] = [];
	const large = (workload === 'manuscript') !== (fault === 'profile');
	const prose = large ? Array(54).fill('example').join(' ') : '';
	const events: string[] = [];
	const pending = Promise.withResolvers<unknown>();
	const confirmation = Promise.withResolvers<unknown>();
	const waiting = Promise.withResolvers<void>();
	const cancelling = Promise.withResolvers<void>();
	let receive!: Receive;
	let mode: Mode = 'live';
	let pass = 0;
	let read = 0;
	let request = '';
	let delivery = 1;
	let operation: 'read' | 'receipt' | 'cleanup' | undefined;
	async function refresh(modes: Mode[]) {
		delivery++;
		await receive({ v: 1, deliveryId: token(delivery), modes });
	}
	async function send(raw: string, channel?: Receive) {
		const message = JSON.parse(raw);
		events.push(message.op);
		if (channel) {
			receive = channel;
			if (trial !== 'idle') {
				await receive(hint);
			}
		}
		if (message.op === 'begin') {
			pass++;
			mode = message.freshness;
			read = 0;
			return { v: 1, result: { passId: token(pass) } };
		}
		if (message.op === 'abandon') {
			operation = 'cleanup';
		}
		if (message.op === 'complete' && trial === 'active') {
			totals.push(message.total);
			operation = 'receipt';
			if (stall === 'receipt' && pass === 2) {
				waiting.resolve();
				return pending.promise;
			}
			if (pass === 2) {
				await refresh(['recorded']);
			} else if (pass === 3 || pass === 4) {
				await refresh(['live']);
			} else if (pass === 5) {
				await refresh(['recorded']);
			}
		}
		return ack;
	}
	async function invoke(_route: string, raw: string) {
		const message = JSON.parse(raw);
		const revision = pass <= 2 ? 0 : pass <= 4 ? 1 : 2;
		if (message.op === 'snapshotContent') {
			const chapters = Array.from({ length: 100 }, (_, i) => ({
				id: token(i + 1),
				title: `Chapter ${i + 1}`,
				contentVersion: String(i === 41 ? revision : 0),
			}));
			if (fault === 'order' && pass === 2) {
				chapters.reverse();
			}
			if (fault === 'version' && pass === 5) {
				chapters[41].contentVersion = '0';
			}
			return binary({
				snapshotId: token(pass),
				freshness: mode,
				version: String(pass),
				title: 'Manuscript',
				chapters,
			});
		}
		if (message.op === 'readContent') {
			operation = 'read';
			read++;
			if ((trial === 'cancel' || stall === 'read') && pass === 2 && read === held) {
				request = message.requestId;
				waiting.resolve();
				return pending.promise;
			}
			const number = parseInt(message.chapterId, 16);
			const suffix = number === 42 ? ['', ' extra', ' extra again'][revision] : '';
			const title = `Chapter ${number}${fault === 'edit' && revision ? ' wrong' : suffix}`;
			if (!large) {
				return paragraph(title);
			}
			const block = (text: string, bold = false) => ({
				kind: 'paragraph',
				runs: [{ text, bold, italic: false }],
			});
			const body = Array(37).fill(block(prose));
			if (fault === 'paragraph') {
				body[0] = block(`${prose} extra`);
				body[1] = block(prose.slice(8));
			} else if (fault === 'format') {
				body[36] = block(prose, true);
			}
			return binary([block(title), ...body]);
		}
		events.push(message.op);
		if (message.op === 'cancel') {
			expect(message).toEqual({ v: 1, credential: token(501), op: 'cancel', requestId: request });
			cancelling.resolve();
			return confirmation.promise;
		}
		if (message.op === 'disposeContent' && pass === 2 && invalidDisposal) {
			throw { v: 1, code: 'invalid-input' };
		}
		return ack;
	}
	const consumer = createConsumer(
		session,
		token(501),
		send,
		invoke,
		vi.fn(),
		async () => {},
		undefined,
		metrics,
	);
	await consumer.bind();
	function progress() {
		return { pass, mode, operation, ordinal: operation === 'read' ? read : null };
	}
	return {
		receive,
		consumer,
		metrics,
		totals,
		events,
		pending,
		confirmation,
		waiting,
		cancelling,
		progress,
	};
}

it.each(['read', 'receipt'] as const)('preserves the stalled %s before cleanup', async (stall) => {
	const send = vi.fn(async (_raw: string) => null);
	const tracker = trackProgress(session, 'consumer', send);
	const host = await setup('active', 42, false, stall, tracker);
	const result = scenario(75000, host.metrics.result, host.consumer.signal);
	const rejected = expect(result).rejects.toThrow('deadline-exceeded');
	await host.waiting.promise;
	const budget = stall === 'read' ? 30000 : 2000;
	await vi.advanceTimersByTimeAsync(999);
	expect(send).not.toHaveBeenCalled();
	await vi.advanceTimersByTimeAsync(budget - 1000);
	expect(host.consumer.signal.aborted).toBe(false);
	const before = host.progress();
	await vi.advanceTimersByTimeAsync(1);
	await rejected;
	expect(host.events.at(-1)).toBe('abandon');
	expect(host.progress().operation).toBe('cleanup');
	expect(send).toHaveBeenCalledOnce();
	expect(JSON.parse(send.mock.calls[0][0]).progress).toEqual({
		step: 1,
		phase: stall,
		pass: 2,
		ordinal: stall === 'read' ? 42 : null,
	});
	expect(before).toEqual({
		pass: 2,
		mode: 'recorded',
		operation: stall,
		ordinal: stall === 'read' ? 42 : null,
	});
	expect(host.events.filter((op) => op === 'complete')).toHaveLength(stall === 'read' ? 1 : 2);
});

it('marks a quick read rejection before failing disposal and abandonment', async () => {
	const send = vi.fn(async (_raw: string) => null);
	const tracker = trackProgress(session, 'consumer', send);
	const host = await setup('active', 7, true, 'read', tracker);
	await host.waiting.promise;
	host.pending.reject({ v: 1, code: 'unavailable' });
	await vi.advanceTimersByTimeAsync(2000);
	expect(host.events.slice(-2)).toEqual(['disposeContent', 'abandon']);
	expect(send).toHaveBeenCalledOnce();
	expect(JSON.parse(send.mock.calls[0][0]).progress).toEqual({
		step: 1,
		phase: 'read',
		pass: 2,
		ordinal: 7,
	});
});

function paragraph(text: string) {
	return binary([{ kind: 'paragraph', runs: [{ text, bold: false, italic: false }] }]);
}

it('counts both modes independently, including a recorded-first refresh and 204 reads', async () => {
	const send = vi.fn(async () => null);
	const tracker = trackProgress(session, 'consumer', send);
	const host = await setup('active', 2, false, undefined, tracker);
	const result = await host.metrics.result();
	await vi.advanceTimersByTimeAsync(1000);
	expect(send).not.toHaveBeenCalled();
	expect(result.passes.map(({ mode, reads }) => [mode, reads])).toEqual([
		['live', 100],
		['recorded', 100],
		['recorded', 1],
		['live', 1],
		['live', 1],
		['recorded', 1],
	]);
	expect(result.passes.every((row) => row.disposeUs === 0 && row.receiptUs === 0)).toBe(true);
	expect(host.consumer.signal.aborted).toBe(false);
});

if (process.env.WIDE_TEST_MANUSCRIPT === '1') {
	it('counts 204 manuscript bodies through the adapter and independent mode caches', async () => {
		const host = await setup('active', 2, false, undefined, undefined, 'manuscript');
		const result = await scenario(75000, host.metrics.result, host.consumer.signal);
		expect(host.totals).toEqual([200000, 200000, 200001, 200001, 200002, 200002]);
		expect(result.passes.map((row) => row.reads)).toEqual([100, 100, 1, 1, 1, 1]);
		expect(host.events.filter((op) => op === 'disposeContent')).toHaveLength(6);
	});

	it('abandons an interrupted manuscript pass without publishing a partial count', async () => {
		const host = await setup('cancel', 2, true, undefined, undefined, 'manuscript');
		await host.waiting.promise;
		await host.receive(cancellation);
		await host.cancelling.promise;
		host.confirmation.resolve(ack);
		host.pending.reject({ v: 1, code: 'cancelled' });
		const result = await scenario(75000, host.metrics.result, host.consumer.signal);
		expect(result.passes.map((row) => row.reads)).toEqual([100, 1]);
		expect(host.events.slice(-3)).toEqual(['cancel', 'disposeContent', 'abandon']);
		expect(host.events.filter((op) => op === 'complete')).toHaveLength(1);
	});

	it.each(['profile', 'order', 'version', 'edit', 'paragraph', 'format'] as const)(
		'rejects manuscript %s mismatch and releases the snapshot',
		async (fault) => {
			const host = await setup('active', 2, false, undefined, undefined, 'manuscript', fault);
			await vi.advanceTimersByTimeAsync(0);
			expect(host.consumer.signal.aborted).toBe(true);
			expect(host.events.slice(-2)).toEqual(['disposeContent', 'abandon']);
		},
	);

	it('rejects manuscript bodies in the small workload', async () => {
		const host = await setup('active', 2, false, undefined, undefined, 'small', 'profile');
		await vi.advanceTimersByTimeAsync(0);
		expect(host.consumer.signal.aborted).toBe(true);
		expect(host.events.slice(-2)).toEqual(['disposeContent', 'abandon']);
	});
}

it.each(['ack', 'invoke', 'admitted'])(
	'drains both cancellation outcomes before disposal: %s first',
	async (first) => {
		const host = await setup('cancel', 2, first !== 'admitted');
		await host.waiting.promise;
		await host.receive(cancellation);
		await host.cancelling.promise;
		await expect(host.receive(cancellation)).rejects.toThrow();
		await vi.advanceTimersByTimeAsync(3);
		if (first === 'ack') {
			host.confirmation.resolve(ack);
		} else if (first === 'admitted') {
			host.pending.resolve(paragraph('Chapter 2'));
		} else {
			host.pending.reject({ v: 1, code: 'cancelled' });
		}
		await vi.advanceTimersByTimeAsync(1);
		expect(host.events.at(-1)).toBe('cancel');
		if (first === 'ack') {
			host.pending.reject({ v: 1, code: 'cancelled' });
		} else {
			host.confirmation.resolve(ack);
		}
		const result = await host.metrics.result();
		expect(host.events.slice(-3)).toEqual(['cancel', 'disposeContent', 'abandon']);
		expect(host.events.filter((op) => op === 'complete')).toHaveLength(1);
		expect(result.abortUs).toBe(0);
		expect(result.rejectUs).toBe(first === 'ack' ? 4000 : first === 'invoke' ? 3000 : null);
		expect(result.passes[1]).toEqual({
			pass: 2,
			mode: 'recorded',
			reads: 1,
			disposeUs: 4000,
			receiptUs: null,
		});
	},
);

it('does not retry a missing cancellation acknowledgement or dispose before the invoke settles', async () => {
	const host = await setup('cancel');
	await host.waiting.promise;
	await host.receive(cancellation);
	await host.cancelling.promise;
	await vi.advanceTimersByTimeAsync(2001);
	expect(host.events.at(-1)).toBe('cancel');
	host.pending.reject({ v: 1, code: 'cancelled' });
	await vi.advanceTimersByTimeAsync(0);
	expect(host.events.filter((op) => op === 'cancel')).toHaveLength(1);
	expect(host.events.slice(-2)).toEqual(['disposeContent', 'abandon']);
	expect(host.consumer.signal.reason.message).toBe('deadline-exceeded');
});

it('does not cancel the next request when the matching read already succeeded', async () => {
	const host = await setup('cancel', 3);
	await host.waiting.promise;
	await host.receive(cancellation);
	host.pending.resolve(paragraph('Chapter 3'));
	const result = await host.metrics.result();
	expect(host.events).not.toContain('cancel');
	expect(result.passes[1].reads).toBe(100);
	expect(result.passes[1].receiptUs).toBe(0);
	expect(result.abortUs).toBeNull();
	expect(result.rejectUs).toBeNull();
});

it('does not forgive invalid disposal without a failed cancelled read', async () => {
	const host = await setup('cancel', 0, true);
	await vi.advanceTimersByTimeAsync(0);
	expect(host.consumer.signal.aborted).toBe(true);
	expect(host.events.at(-1)).toBe('abandon');
});
