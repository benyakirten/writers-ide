import { afterEach, describe, expect, it, vi } from 'vitest';
import { content } from './adapter';
import { blocks, description } from './decode';
import { chapter, draft, scenarios } from './scenarios';
import { editor, frames } from './upload';
import { chapterLimit, encoder, outlineLimit } from './wire';

const attemptId = '0123456789abcdef'.repeat(2);
const notice = { v: 1, attemptId, freshness: 'live' };
const ack = { v: 1, result: null };
const summary = {
	snapshotId: attemptId,
	freshness: 'live',
	version: 'v1',
	title: 'Manuscript',
	chapters: [{ ...chapter(1), contentVersion: 'body' }],
};
function binary(result: unknown) {
	return encoder.encode(JSON.stringify({ v: 1, result })).buffer;
}
function receipt(frame: Uint8Array) {
	const view = new DataView(frame.buffer);
	const stream = view.getUint16(18);
	const nextOffset = view.getUint32(20) + view.getUint32(28);
	return { v: 1, result: { attemptId, stream, nextOffset } };
}

afterEach(() => {
	vi.useRealTimers();
});

describe('editor transfer', () => {
	it.each([1, 65503, 65504, 65505, chapterLimit])(
		'frames %i bytes with big-endian offsets',
		(total) => {
			const data = new Uint8Array(total).fill(37);
			let offset = 0;
			for (const { frame, nextOffset } of frames(attemptId, 258, { total, parts: [data] })) {
				const view = new DataView(frame.buffer);
				expect(frame.slice(0, 2)).toEqual(new Uint8Array([1, 2]));
				expect(view.getBigUint64(2)).toBe(0x0123456789abcdefn);
				expect(view.getBigUint64(10)).toBe(0x0123456789abcdefn);
				expect(view.getUint16(18)).toBe(258);
				expect(view.getUint32(20)).toBe(offset);
				expect(view.getUint32(24)).toBe(total);
				expect(view.getUint32(28)).toBe(Math.min(total - offset, 65504));
				expect(frame.byteLength).toBe(32 + nextOffset - offset);
				expect(frame.subarray(32).every((byte) => byte === 37)).toBe(true);
				offset = nextOffset;
			}
			expect(offset).toBe(total);
		},
	);
	it('rejects oversize, empty and incomplete streams', () => {
		for (const [stream, total] of [
			[0, outlineLimit + 1],
			[1, chapterLimit + 1],
			[1, 0],
			[1, 2],
		]) {
			expect(() =>
				Array.from(frames(attemptId, stream, { total, parts: [new Uint8Array(1)] })),
			).toThrow();
		}
	});
	it('skips recorded uploads and reconstructs the generated UTF-8 streams including a split scalar', async () => {
		const messages: Record<string, unknown>[] = [];
		const streams = new Map<number, Uint8Array>();
		const capture = editor('session', attemptId, async (body) => {
			if (typeof body === 'string') {
				messages.push(JSON.parse(body));
				return ack;
			}
			const reply = receipt(body);
			const { stream } = reply.result;
			const view = new DataView(body.buffer);
			expect(body[1]).toBe(stream ? 2 : 1);
			const data = streams.get(stream) ?? new Uint8Array(view.getUint32(24));
			data.set(body.subarray(32), view.getUint32(20));
			streams.set(stream, data);
			return reply;
		});
		await capture({ ...notice, freshness: 'recorded' });
		expect(messages).toEqual([
			{ v: 1, op: 'pin', session: 'session', positionId: attemptId, attemptId },
			{ v: 1, op: 'finish', session: 'session', attemptId },
		]);
		expect(streams.size).toBe(0);
		const decoder = new TextDecoder('utf-8', { fatal: true });
		for (const [index, scenario] of scenarios.entries()) {
			streams.clear();
			await capture(notice);
			expect(messages.at(-2)?.sequence).toBe(String(index + 1));
			const plan = JSON.parse(decoder.decode(streams.get(0)));
			expect(plan.edits.length).toBe(scenario === 'many' ? 98 : 1);
			expect(plan.outline?.length).toBe(scenario === 'many' ? 100 : undefined);
			expect(streams.size).toBe(plan.edits.length + 1);
			const bytes = streams.get(1)!;
			if (scenario === 'unicode') {
				expect(() => decoder.decode(bytes.subarray(0, 65504))).toThrow();
			}
			const doc = JSON.parse(decoder.decode(bytes));
			const { first, unit, copies } = draft(scenario, 1);
			expect(doc.content[0].content[0].text === first + unit.repeat(copies)).toBe(true);
		}
	});
	it.each(['lost', 'mismatch', 'extra'])(
		'stops on %s receipt without sending a second frame',
		async (fault) => {
			vi.useFakeTimers();
			const calls: string[] = [];
			const capture = editor('session', attemptId, async (body) => {
				if (typeof body === 'string') {
					calls.push(JSON.parse(body).op);
					return ack;
				}
				calls.push('frame');
				if (fault === 'lost') {
					return new Promise(() => {});
				}
				const { result } = receipt(body);
				return {
					v: 1,
					result: fault === 'mismatch' ? { ...result, nextOffset: 0 } : { ...result, extra: 1 },
				};
			});
			const outcome = expect(capture(notice)).rejects.toThrow();
			await vi.advanceTimersByTimeAsync(1999);
			if (fault === 'lost') {
				expect(calls).toEqual(['pin', 'frame']);
			}
			await vi.advanceTimersByTimeAsync(1);
			await outcome;
			expect(calls).toEqual(['pin', 'frame', 'abort']);
		},
	);
});

describe('binary replies', () => {
	it('rejects invalid UTF-8, duplicate escaped keys, malformed schemas and oversized envelopes', () => {
		const duplicate = encoder.encode('{"v":1,"\\u0076":1,"result":[{"kind":"pageBreak"}]}');
		for (const reply of [
			new Uint8Array([255]).buffer,
			duplicate.buffer,
			new ArrayBuffer(chapterLimit + 1),
			binary([{ kind: 'pageBreak', extra: 1 }]),
			binary([{ kind: 'heading', level: 7, runs: [] }]),
			binary([{ kind: 'paragraph', runs: [{ text: '\ud800', bold: false, italic: false }] }]),
		]) {
			expect(() => blocks(reply)).toThrow();
		}
		const twice = [...summary.chapters, ...summary.chapters];
		expect(() => description(binary({ ...summary, chapters: twice }), 'live', vi.fn())).toThrow();
		expect(() => description(binary(summary), 'recorded', vi.fn())).toThrow();
	});
	it('preserves authored formatting and escaped text', () => {
		const content = [
			{ kind: 'heading', level: 6, runs: [{ text: '\\"}:🌊', bold: true, italic: false }] },
			{ kind: 'paragraph', runs: [] },
			{ kind: 'pageBreak' },
		];
		expect(blocks(binary(content))).toEqual(content);
	});
});

describe('consumer lifecycle', () => {
	it('does not dispatch pre-aborted setup or read beyond the remaining lifetime', async () => {
		vi.useFakeTimers();
		const calls: string[] = [];
		const snapshot = content(
			'credential',
			async (_, raw) => {
				const { op } = JSON.parse(raw);
				calls.push(op);
				if (op === 'snapshotContent') {
					return binary(summary);
				}
				if (op === 'readContent') {
					return new Promise(() => {});
				}
				return ack;
			},
			vi.fn(),
		);
		await expect(snapshot('live', AbortSignal.abort())).rejects.toThrow('cancelled');
		expect(calls).toEqual([]);
		const handle = await snapshot('live');
		await vi.advanceTimersByTimeAsync(59_000);
		const pending = expect(handle.readChapter(chapter(1).id)).rejects.toThrow('deadline-exceeded');
		await vi.advanceTimersByTimeAsync(1000);
		await pending;
		await expect(handle.readChapter(chapter(1).id)).rejects.toThrow('deadline-exceeded');
		await handle.dispose();
		expect(calls).toEqual([
			'snapshotContent',
			'claimContent',
			'readContent',
			'cancel',
			'disposeContent',
		]);
	});
	it('cancels a read without disposing, suppresses late delivery and reuses only the setup ID for disposal', async () => {
		const calls: string[] = [];
		const pending = Promise.withResolvers<unknown>();
		const snapshot = content(
			'credential',
			async (_, raw) => {
				const { op, requestId } = JSON.parse(raw);
				calls.push(op + requestId);
				if (op === 'snapshotContent') {
					return binary(summary);
				}
				if (op === 'readContent') {
					return requestId === '2' ? pending.promise : binary([{ kind: 'pageBreak' }]);
				}
				return ack;
			},
			vi.fn(),
		);
		const handle = await snapshot('live');
		expect(handle).not.toHaveProperty('snapshotId');
		const controller = new AbortController();
		const read = handle.readChapter(chapter(1).id, controller.signal);
		controller.abort();
		await expect(read).rejects.toThrow('cancelled');
		pending.resolve(binary([{ kind: 'pageBreak' }]));
		await handle.readChapter(chapter(1).id);
		await handle.dispose();
		await handle.dispose();
		await expect(handle.readChapter(chapter(1).id)).rejects.toThrow();
		expect(calls).toEqual([
			'snapshotContent1',
			'claimContent1',
			'readContent2',
			'cancel2',
			'readContent3',
			'disposeContent1',
		]);
	});
	it.each(['description', 'claim'])(
		'uses one setup deadline and disposes after late %s',
		async (lost) => {
			vi.useFakeTimers();
			const calls: string[] = [];
			const pending = Promise.withResolvers<unknown>();
			const snapshot = content(
				'credential',
				async (_, raw) => {
					const { op } = JSON.parse(raw);
					calls.push(op);
					if (op === 'snapshotContent') {
						await new Promise((resolve) => setTimeout(resolve, 9000));
						return lost === 'description' ? pending.promise : binary(summary);
					}
					return op === 'claimContent' ? pending.promise : ack;
				},
				vi.fn(),
			);
			const outcome = expect(snapshot('live')).rejects.toThrow('deadline-exceeded');
			await vi.advanceTimersByTimeAsync(10000);
			await outcome;
			pending.resolve(lost === 'description' ? binary(summary) : ack);
			await vi.advanceTimersByTimeAsync(0);
			expect(calls).toEqual([
				'snapshotContent',
				lost === 'description' ? 'cancel' : 'claimContent',
				'disposeContent',
			]);
		},
	);
});
