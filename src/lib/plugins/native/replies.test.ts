import { describe, expect, it } from 'vitest';
import failures from '../../../../packages-js/plugins/native-errors.test.json';
import { ack, attachment, offer, page, read, rejection, update } from './replies';

const status = {
	revision: 'r',
	initialized: true,
	reconciling: false,
	needsReconciliation: false,
	lastReconciledAt: null,
	lastError: null,
};
const file = { path: 'a', kind: 'file', sizeBytes: 1, modifiedAt: null };
const result = { entries: [file], status, nextToken: 'next' };
const attached = { credential: 'c', projectFiles: true, externalLinks: false };

function padding(envelope: object, limit: number) {
	const json = JSON.stringify(envelope);
	const encoded = new TextEncoder().encode(json);
	return 'x'.repeat(limit - encoded.length);
}

describe('native v1 replies', () => {
	it('distinguishes offers, attachment results and acknowledgements', () => {
		const start = { attemptId: 'a', ticket: 't' };
		expect(offer({ v: 1, ...start })).toEqual(start);
		const copy = attachment({ v: 1, result: attached });
		expect(copy).toEqual(attached);
		expect(copy).not.toBe(attached);
		expect(ack({ v: 1, result: null })).toBeUndefined();
		expect(() => offer({ v: 1, result: start })).toThrow();
		expect(() => offer({ v: 1, ...start, ticket: '' })).toThrow();
		expect(() => attachment({ v: 1, result: { ...attached, projectFiles: 1 } })).toThrow();
		expect(() => attachment({ v: 1, result: { ...attached, ticket: 'secret' } })).toThrow();
		expect(() => ack({ v: 1, result: false })).toThrow();
	});

	it('accepts exactly the shared Rust/SDK error records without forwarding other data', () => {
		expect(failures).toHaveLength(11);
		for (const failure of failures) {
			expect(rejection(failure)).toBe(failure.code);
		}
		for (const value of [
			{ v: 1, code: 'secret' },
			{ v: 1, code: 'io', message: 'secret' },
			new Error('secret'),
		]) {
			expect(() => rejection(value)).toThrow('Invalid native reply');
		}
	});

	it('requires exact own data properties and never parses strings or invokes getters', () => {
		const ok = { v: 1, result: null };
		const hidden = Object.defineProperty({ ...ok }, 'secret', { value: 1 });
		const accessor = Object.defineProperty({ ...ok }, 'result', {
			get: () => {
				throw new Error('secret');
			},
		});
		for (const value of [
			null,
			JSON.stringify(ok),
			{ v: 1 },
			{ ...ok, v: '1' },
			{ ...ok, v: 2 },
			Object.create(ok),
			hidden,
			accessor,
			{ ...ok, [Symbol()]: 1 },
		]) {
			expect(() => ack(value)).toThrow('Invalid native reply');
		}
	});

	it('counts escaped and multibyte fields in the 4 KiB envelopes', () => {
		const start = { v: 1, attemptId: 'a', ticket: '\n雪' };
		start.ticket += padding(start, 4096);
		expect(offer(start).ticket).toBe(start.ticket);
		start.ticket += 'x';
		expect(() => offer(start)).toThrow();
		const message = { v: 1, result: { ...attached } };
		message.result.credential += padding(message, 4096);
		expect(attachment(message)).toEqual(message.result);
		message.result.credential += 'x';
		expect(() => attachment(message)).toThrow();
	});

	it('copies page and channel snapshots and preserves signed times and nullable observations', () => {
		const snapshot = {
			...status,
			lastReconciledAt: -1,
			lastError: 'Scan incomplete',
			needsReconciliation: true,
		};
		const entries = [
			file,
			{ path: 'b', kind: 'directory', sizeBytes: null, modifiedAt: -1 },
			{ path: 'c', kind: 'unsupported', sizeBytes: null, modifiedAt: null },
		];
		const payload = { entries, status: snapshot, nextToken: null };
		const copy = page({ v: 1, result: payload });
		expect(copy).toEqual(payload);
		expect(copy).not.toBe(payload);
		expect(copy.entries).not.toBe(entries);
		expect(copy.entries[0]).not.toBe(file);
		expect(copy.status).not.toBe(snapshot);
		const current = update({ v: 1, requestId: '2', status: snapshot }, '2');
		expect(current).toEqual(snapshot);
		expect(current).not.toBe(snapshot);
	});

	it('correlates the canonical positive decimal subscription ID', () => {
		for (const requestId of ['', '0', '01', '-1', '1.2', '1\n']) {
			expect(() => update({ v: 1, requestId, status }, requestId)).toThrow();
		}
		expect(() => update({ v: 1, requestId: '2', status }, '1')).toThrow();
	});

	it('rejects invalid metadata, unsafe paths and extra nested fields', () => {
		for (const change of [
			{ kind: 'link' },
			{ kind: 'directory' },
			{ kind: 'unsupported', sizeBytes: null, modifiedAt: 1 },
			{ sizeBytes: -1 },
			{ sizeBytes: 1.5 },
			{ modifiedAt: 2 ** 53 },
			{ target: 'secret' },
			...['', '/private', '../a', 'a/../b', 'a//b', 'C:/a', 'a\\b', 'a\0b', '\ud800'].map(
				(path) => ({ path }),
			),
		]) {
			const entries = [{ ...file, ...change }];
			expect(() => page({ v: 1, result: { ...result, entries } })).toThrow();
		}
		for (const change of [
			{ revision: '' },
			{ lastError: {} },
			{ initialized: 0 },
			{ lastReconciledAt: NaN },
			{ extra: 1 },
		]) {
			expect(() =>
				update({ v: 1, requestId: '1', status: { ...status, ...change } }, '1'),
			).toThrow();
		}
		expect(() => page({ v: 1, result: { ...result, nextToken: 1 } })).toThrow();
	});

	it('bounds the embedded status separately from the complete update', () => {
		const snapshot = { ...status, lastError: '雪' };
		const message = { v: 1, requestId: '2', status: snapshot };
		snapshot.lastError += padding(message, 16 * 1024);
		expect(update(message, '2')).toEqual(snapshot);
		snapshot.lastError += 'x';
		expect(() => update(message, '2')).toThrow();
		const response = { v: 1, result: { ...result, status: snapshot } };
		snapshot.lastError += padding(snapshot, 16 * 1024);
		expect(page(response).status).toEqual(snapshot);
		snapshot.lastError += 'x';
		expect(() => page(response)).toThrow();
	});

	it('requires a dense plain array of at most 256 entries and counts separators in 1 MiB', () => {
		const entries = Array.from({ length: 256 }, (_, index) => ({ ...file, path: `雪/${index}` }));
		const message = { v: 1, result: { ...result, entries } };
		message.result.nextToken += padding(message, 1024 * 1024);
		expect(page(message).entries).toHaveLength(256);
		message.result.nextToken += 'x';
		expect(() => page(message)).toThrow();
		for (const rows of [[...entries, file], new Array(1), Object.assign([file], { extra: true })]) {
			expect(() => page({ v: 1, result: { ...result, entries: rows } })).toThrow();
		}
	});

	it('copies only ArrayBuffer reads up to 16 MiB', () => {
		const source = new Uint8Array([1, 2]);
		const copy = read(source.buffer);
		source[0] = 3;
		expect(copy).toEqual(new Uint8Array([1, 2]));
		const limit = 16 * 1024 * 1024;
		expect(read(new ArrayBuffer(limit))).toHaveLength(limit);
		const oversized = Object.defineProperty(new ArrayBuffer(limit + 1), 'byteLength', { value: 0 });
		for (const value of [
			oversized,
			source,
			[1, 2],
			new DataView(source.buffer),
			Object.create(ArrayBuffer.prototype),
		]) {
			expect(() => read(value)).toThrow();
		}
	});
});
