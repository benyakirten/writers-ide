import { afterEach, expect, it, vi } from 'vitest';
import { isNativeServiceError } from '@writers-ide/plugins/native';
import { attachNative, type NativePort } from './adapter';
import type { IndexChannel, Route } from './transport';

const offer = { v: 1, attemptId: 'a', ticket: 'once' };
const attached = {
	v: 1,
	result: { credential: 'private', projectFiles: true, externalLinks: true },
};
const ack = { v: 1, result: null };
const status = {
	revision: 'r1',
	initialized: true,
	reconciling: false,
	needsReconciliation: false,
	lastReconciledAt: null,
	lastError: null,
};
function notice(id: string, requestId = '1') {
	return { v: 1, requestId, deliveryId: id.repeat(32) };
}

function taken(id: string, requestId = '1') {
	const { deliveryId } = notice(id);
	return {
		v: 1,
		result: { requestId, deliveryId, status: { ...status, reconciling: id === '2' } },
	};
}

afterEach(() => {
	vi.useRealTimers();
});

type Call = { route: Route; body: Record<string, unknown>; channel?: IndexChannel };
function fixture() {
	const calls: Call[] = [];
	const replies: Array<() => unknown> = [];
	const reportListenerError = vi.fn();
	const port: NativePort = {
		async invoke(route, raw, channel) {
			const body = JSON.parse(raw);
			calls.push({ route, body, channel });
			const next = replies.shift();
			if (next) {
				return next();
			}
			if (body.op === 'takeIndex') {
				return taken(body.deliveryId[0], body.requestId);
			}
			return body.op === 'attach' ? attached : ack;
		},
		message: (code) => `localized: ${code}`,
		reportListenerError,
	};
	const operations = () => calls.map((call) => call.body.op);
	return { calls, port, replies, operations, reportListenerError };
}

async function active() {
	const test = fixture();
	const activation = await attachNative(test.port, offer);
	await activation.confirm();
	test.calls.length = 0;
	const { projectFiles, externalLinks } = activation.services;
	if (!projectFiles || !externalLinks) {
		throw new Error('Expected both service groups');
	}
	return { ...test, activation, files: projectFiles, links: externalLinks };
}

it('keeps the credential and lifecycle private and respects the returned service flags', async () => {
	const { port, replies, calls, operations } = fixture();
	replies.push(() => ({ v: 1, result: { ...attached.result, projectFiles: false } }));
	const activation = await attachNative(port, offer);
	expect(calls[0]).toMatchObject({ route: 'plugin_activation', body: { ...offer, op: 'attach' } });
	expect(activation.services.projectFiles).toBeNull();
	expect(Object.isFrozen(activation.services)).toBe(true);
	expect(Object.isFrozen(activation.services.externalLinks)).toBe(true);
	expect(JSON.stringify(activation.services)).not.toContain('private');
	await Promise.all([activation.confirm(), activation.confirm()]);
	await Promise.all([activation.end(), activation.end()]);
	await expect(activation.confirm()).rejects.toMatchObject({ code: 'revoked' });
	await expect(
		activation.services.externalLinks?.open('https://example.org'),
	).rejects.toMatchObject({ code: 'revoked' });
	expect(operations()).toEqual(['attach', 'confirm', 'end']);
});

it('requires acknowledged abandonment before a single fresh attachment', async () => {
	const { port, replies, calls, operations } = fixture();
	const abandoned = Promise.withResolvers<unknown>();
	replies.push(
		() => Promise.reject('lost'),
		() => abandoned.promise,
	);
	const recover = vi.fn(async () => ({ v: 1, attemptId: 'b', ticket: 'new' }));
	const pending = attachNative(port, offer, recover);
	await vi.waitFor(() => expect(operations()).toEqual(['attach', 'abandon']));
	expect(recover).not.toHaveBeenCalled();
	expect(calls[1].body).toEqual({ v: 1, op: 'abandon', attemptId: 'a' });
	abandoned.resolve(ack);
	const activation = await pending;
	await activation.confirm();
	expect(recover).toHaveBeenCalledOnce();
	expect(calls[2].body).toEqual({ v: 1, op: 'attach', attemptId: 'b', ticket: 'new' });
	expect(calls[3].body).toEqual({ v: 1, op: 'confirm', attemptId: 'b', credential: 'private' });
});

it('does not recover explicit refusals, uncertain abandonment or a repeated ticket', async () => {
	for (const scenario of ['refused', 'uncertain', 'replay', 'exhausted']) {
		const { port, replies, operations } = fixture();
		const recover = vi.fn(async () => ({
			v: 1,
			attemptId: 'b',
			ticket: scenario === 'replay' ? 'once' : 'new',
		}));
		if (scenario === 'refused') {
			replies.push(() => Promise.reject({ v: 1, code: 'unavailable' }));
		} else {
			replies.push(
				() => null,
				() => (scenario === 'uncertain' ? null : ack),
				() => null,
			);
		}
		await expect(attachNative(port, offer, recover)).rejects.toMatchObject({ code: 'unavailable' });
		expect(recover).toHaveBeenCalledTimes(
			scenario === 'replay' || scenario === 'exhausted' ? 1 : 0,
		);
		expect(operations().filter((op) => op === 'attach')).toHaveLength(
			scenario === 'exhausted' ? 2 : 1,
		);
	}
});

it('repeats uncertain confirmation once and ends authority after exhaustion', async () => {
	for (const succeeds of [true, false]) {
		const { port, replies, calls, operations } = fixture();
		const activation = await attachNative(port, offer);
		replies.push(
			() => Promise.reject('lost'),
			() => (succeeds ? ack : null),
		);
		if (succeeds) {
			await activation.confirm();
			expect(operations()).toEqual(['attach', 'confirm', 'confirm']);
		} else {
			await expect(activation.confirm()).rejects.toMatchObject({ code: 'unavailable' });
			expect(operations()).toEqual(['attach', 'confirm', 'confirm', 'end']);
		}
		expect(calls[1].body).toEqual(calls[2].body);
	}
});

it('ends pending setup and ignores late confirmation and read results', async () => {
	const { port, replies, operations } = fixture();
	const activation = await attachNative(port, offer);
	const bytes = Promise.withResolvers<unknown>();
	const confirmation = Promise.withResolvers<unknown>();
	replies.push(
		() => bytes.promise,
		() => confirmation.promise,
	);
	const read = activation.services.projectFiles?.read('fixture.bin');
	const confirmed = activation.confirm();
	await activation.end();
	await expect(read).rejects.toMatchObject({ code: 'revoked' });
	await expect(confirmed).rejects.toMatchObject({ code: 'revoked' });
	confirmation.resolve(ack);
	bytes.resolve(new ArrayBuffer(2));
	expect(operations()).toEqual(['attach', 'read', 'confirm', 'end']);
});

it('sends exact operation fields with increasing IDs and correlates out-of-order replies', async () => {
	const { files, links, calls, replies } = await active();
	const binary = Promise.withResolvers<unknown>();
	const page = { status, entries: [], nextToken: null };
	replies.push(
		() => binary.promise,
		() => ({ v: 1, result: page }),
	);
	const pending = files.read('fixture.bin');
	await expect(files.queryIndex('.', { after: 'cursor' })).resolves.toEqual(page);
	await links.open('https://example.org/');
	const bytes = new Uint8Array([87, 73, 68, 69, 0, 255, 128, 10]);
	binary.resolve(bytes.buffer);
	await expect(pending).resolves.toEqual(bytes);
	const common = { v: 1, credential: 'private' };
	expect(calls.map((call) => call.body)).toEqual([
		{ ...common, requestId: '1', op: 'read', path: 'fixture.bin' },
		{ ...common, requestId: '2', op: 'queryIndex', directory: '.', after: 'cursor' },
		{ ...common, requestId: '3', op: 'open', url: 'https://example.org/' },
	]);
	expect(calls.every((call) => call.route === 'plugin_request' && !call.channel)).toBe(true);
});

it('rejects non-string or oversized arguments before invoking the transport', async () => {
	const { files, links, calls } = await active();
	await expect(files.read('')).rejects.toMatchObject({ code: 'invalid-input' });
	await expect(files.read('\ud800')).rejects.toMatchObject({ code: 'invalid-input' });
	await expect(files.queryIndex('.', { after: '' })).rejects.toMatchObject({
		code: 'invalid-input',
	});
	await expect(
		links.open(new URL('https://example.org') as unknown as string),
	).rejects.toMatchObject({ code: 'invalid-input' });
	await expect(links.open('é'.repeat(4097))).rejects.toMatchObject({ code: 'limit-exceeded' });
	await expect(files.read('"'.repeat(32768))).rejects.toMatchObject({ code: 'limit-exceeded' });
	expect(calls).toHaveLength(0);
});

it('normalizes failures without disclosing transport text or replaying operations', async () => {
	const { files, replies, operations } = await active();
	replies.push(
		() => Promise.reject({ v: 1, code: 'file-changed' }),
		() => Promise.reject(new Error('/secret')),
		() => ({ v: 1, result: [1] }),
	);
	for (const code of ['file-changed', 'unavailable', 'unavailable']) {
		const error = await files.read('x').catch((error: unknown) => error);
		expect(isNativeServiceError(error)).toBe(true);
		expect(error).toMatchObject({ code, message: `localized: ${code}` });
	}
	expect(operations()).toEqual(['read', 'read', 'read']);
});

it('skips pre-aborted calls and cancels a dispatched call once without waiting for cleanup', async () => {
	const { files, links, calls, replies } = await active();
	const controller = new AbortController();
	const options = { signal: controller.signal };
	const result = Promise.withResolvers<unknown>();
	replies.push(
		() => result.promise,
		() => Promise.reject('lost cleanup'),
	);
	const pending = files.read('x', options);
	controller.abort('not public');
	await expect(pending).rejects.toMatchObject({ code: 'cancelled' });
	await expect(links.open('https://example.org/', options)).rejects.toMatchObject({
		code: 'cancelled',
	});
	result.resolve(new ArrayBuffer(1));
	expect(calls).toHaveLength(2);
	expect(calls[1]).toMatchObject({
		route: 'plugin_control',
		body: { v: 1, op: 'cancel', credential: 'private', requestId: '1' },
	});
});

it('revokes outstanding requests and retained handles on authoritative revocation', async () => {
	const { files, links, replies, operations } = await active();
	const late = Promise.withResolvers<unknown>();
	replies.push(
		() => late.promise,
		() => Promise.reject({ v: 1, code: 'revoked' }),
	);
	const pending = files.read('x');
	await expect(links.open('https://example.org/')).rejects.toMatchObject({ code: 'revoked' });
	await expect(pending).rejects.toMatchObject({ code: 'revoked' });
	await expect(files.read('y')).rejects.toMatchObject({ code: 'revoked' });
	late.resolve(new ArrayBuffer(1));
	expect(operations()).toEqual(['read', 'open']);
});

it('reports asynchronous listener failure and releases an established subscription on abort', async () => {
	const { files, calls, operations, reportListenerError } = await active();
	const controller = new AbortController();
	const error = new Error('listener');
	const pending = files.subscribeIndex(
		async () => {
			throw error;
		},
		{ signal: controller.signal },
	);
	const channel = calls[0].channel!;
	channel.receive(notice('1'));
	const dispose = await pending;
	expect(reportListenerError).toHaveBeenCalledWith(error);
	controller.abort();
	dispose();
	expect(channel.signal.aborted).toBe(true);
	expect(operations()).toEqual(['subscribeIndex', 'takeIndex', 'ackIndex', 'dispose']);
});

it.each(['setup', 'receipt'])(
	'waits for %s last and holds one early notice until initial delivery',
	async (last) => {
		vi.useFakeTimers();
		const { files, calls, replies, operations, reportListenerError } = await active();
		const setup = Promise.withResolvers<unknown>();
		const receipt = Promise.withResolvers<unknown>();
		replies.push(
			() => setup.promise,
			() => taken('1'),
			() => receipt.promise,
		);
		const seen: unknown[] = [];
		const pending = files.subscribeIndex((snapshot) => {
			seen.push(snapshot, operations());
			if (snapshot.reconciling) {
				throw new Error('listener');
			}
		});
		const channel = calls[0].channel!;
		channel.receive(notice('1'));
		await vi.advanceTimersByTimeAsync(0);
		const first = ['subscribeIndex', 'takeIndex', 'ackIndex'];
		expect(operations()).toEqual(first);
		const common = { ...notice('1'), credential: 'private' };
		expect(calls.slice(1)).toEqual([
			{ route: 'plugin_request', body: { ...common, op: 'takeIndex' }, channel: undefined },
			{ route: 'plugin_control', body: { ...common, op: 'ackIndex' }, channel: undefined },
		]);
		channel.receive(notice('2'));
		const [early, late] = last === 'setup' ? [receipt, setup] : [setup, receipt];
		early.resolve(ack);
		await vi.advanceTimersByTimeAsync(0);
		expect(seen).toEqual([]);
		expect(operations()).toEqual(first);
		late.resolve(ack);
		const dispose = await pending;
		expect(seen[0]).toEqual(status);
		await vi.advanceTimersByTimeAsync(0);
		expect(seen).toEqual([
			status,
			first,
			{ ...status, reconciling: true },
			[...first, 'takeIndex'],
		]);
		expect(reportListenerError).toHaveBeenCalledOnce();
		expect(operations()).toEqual([...first, 'takeIndex', 'ackIndex']);
		await vi.advanceTimersByTimeAsync(60_000);
		expect(channel.signal.aborted).toBe(false);
		dispose();
		dispose();
		channel.receive(notice('3'));
		expect(operations()).toEqual([...first, 'takeIndex', 'ackIndex', 'dispose']);
	},
);

it.each(['setup', 'notice', 'take', 'receipt'])(
	'times out a missing initial %s and discards late replies',
	async (missing) => {
		vi.useFakeTimers();
		const { files, calls, replies, operations, reportListenerError } = await active();
		const late = Promise.withResolvers<unknown>();
		replies.push(() => (missing === 'setup' ? late.promise : ack));
		if (missing === 'take') {
			replies.push(() => late.promise);
		} else if (missing === 'receipt') {
			replies.push(
				() => taken('1'),
				() => late.promise,
			);
		}
		const listener = vi.fn();
		const pending = files.subscribeIndex(listener);
		const channel = calls[0].channel!;
		if (missing !== 'notice') {
			channel.receive(notice('1'));
		}
		const rejected = expect(pending).rejects.toMatchObject({ code: 'deadline-exceeded' });
		await vi.advanceTimersByTimeAsync(9999);
		expect(channel.signal.aborted).toBe(false);
		await vi.advanceTimersByTimeAsync(1);
		await rejected;
		expect(channel.signal.aborted).toBe(true);
		late.resolve(missing === 'take' ? taken('1') : ack);
		channel.receive(notice('2'));
		await vi.advanceTimersByTimeAsync(0);
		expect(listener).not.toHaveBeenCalled();
		expect(reportListenerError).not.toHaveBeenCalled();
		expect(operations().filter((op) => op === 'dispose')).toHaveLength(1);
		expect(operations().at(-1)).toBe('dispose');
	},
);

it.each(['take', 'receipt'])(
	'isolates a stalled %s and reports its timeout once',
	async (missing) => {
		vi.useFakeTimers();
		const { files, calls, replies, operations, reportListenerError } = await active();
		const listener = vi.fn();
		const pending = files.subscribeIndex(listener);
		const channel = calls[0].channel!;
		channel.receive(notice('1'));
		const dispose = await pending;
		const late = Promise.withResolvers<unknown>();
		if (missing === 'receipt') {
			replies.push(() => taken('2'));
		}
		replies.push(() => late.promise);
		channel.receive(notice('2'));
		await vi.advanceTimersByTimeAsync(0);
		if (missing === 'receipt') {
			channel.receive(notice('3'));
		}
		const other = vi.fn();
		const another = files.subscribeIndex(other);
		const second = calls.at(-1)!.channel!;
		second.receive(notice('4', '2'));
		const release = await another;
		expect(other).toHaveBeenCalledOnce();
		await vi.advanceTimersByTimeAsync(9999);
		expect(channel.signal.aborted).toBe(false);
		await vi.advanceTimersByTimeAsync(1);
		expect(channel.signal.aborted).toBe(true);
		expect(second.signal.aborted).toBe(false);
		expect(operations().at(-1)).toBe('dispose');
		const before = operations();
		late.resolve(missing === 'take' ? taken('2') : ack);
		channel.fail('late');
		dispose();
		await vi.advanceTimersByTimeAsync(0);
		expect(operations()).toEqual(before);
		expect(listener).toHaveBeenCalledTimes(missing === 'take' ? 1 : 2);
		expect(reportListenerError).toHaveBeenCalledOnce();
		expect(reportListenerError).toHaveBeenCalledWith(
			expect.objectContaining({ code: 'deadline-exceeded' }),
		);
		release();
	},
);

it.each(['channel', 'notice', 'take', 'receipt', 'overflow'])(
	'closes on %s failure after setup with sanitized diagnostics',
	async (source) => {
		vi.useFakeTimers();
		const { files, calls, replies, operations, reportListenerError } = await active();
		const pending = files.subscribeIndex(vi.fn());
		const channel = calls[0].channel!;
		channel.receive(notice('1'));
		await pending;
		if (source === 'channel') {
			channel.fail(new Error('secret'));
		} else if (source === 'notice') {
			channel.receive({ v: 1, requestId: '1', status });
		} else {
			if (source === 'take') {
				replies.push(() => taken('3'));
			} else if (source === 'receipt') {
				replies.push(
					() => taken('2'),
					() => Promise.reject('secret'),
				);
			} else {
				replies.push(
					() => taken('2'),
					() => new Promise(() => {}),
				);
			}
			channel.receive(notice('2'));
			await vi.advanceTimersByTimeAsync(0);
			if (source === 'overflow') {
				channel.receive(notice('3'));
				channel.receive(notice('4'));
			}
		}
		expect(channel.signal.aborted).toBe(true);
		expect(operations().at(-1)).toBe('dispose');
		expect(reportListenerError).toHaveBeenCalledOnce();
		expect(reportListenerError.mock.calls[0][0]).toMatchObject({
			code: 'unavailable',
			message: 'localized: unavailable',
		});
		expect(vi.getTimerCount()).toBe(0);
	},
);

it('does not wait for listener promises or take the next notice before receipt', async () => {
	vi.useFakeTimers();
	const { files, calls, replies, operations } = await active();
	const receipt = Promise.withResolvers<unknown>();
	const listener = vi.fn(() => new Promise<void>(() => {}));
	const pending = files.subscribeIndex(listener);
	const channel = calls[0].channel!;
	channel.receive(notice('1'));
	const dispose = await pending;
	replies.push(
		() => taken('2'),
		() => receipt.promise,
	);
	channel.receive(notice('2'));
	await vi.advanceTimersByTimeAsync(0);
	channel.receive(notice('3'));
	expect(operations().at(-1)).toBe('ackIndex');
	expect(listener).toHaveBeenCalledTimes(2);
	receipt.resolve(ack);
	await vi.advanceTimersByTimeAsync(0);
	expect(listener).toHaveBeenCalledTimes(3);
	dispose();
});

it('stops before acknowledging an update if its listener disposes', async () => {
	vi.useFakeTimers();
	const { files, calls, operations } = await active();
	const pending = files.subscribeIndex(({ reconciling }) => {
		if (reconciling) {
			dispose();
		}
	});
	const channel = calls[0].channel!;
	channel.receive(notice('1'));
	const dispose = await pending;
	channel.receive(notice('2'));
	await vi.advanceTimersByTimeAsync(0);
	expect(operations()).toEqual(['subscribeIndex', 'takeIndex', 'ackIndex', 'takeIndex', 'dispose']);
});

it('allows the initial receipt its own deadline once setup has replied', async () => {
	vi.useFakeTimers();
	const { files, calls, replies } = await active();
	const receipt = Promise.withResolvers<unknown>();
	replies.push(
		() => ack,
		() => taken('1'),
		() => receipt.promise,
	);
	const pending = files.subscribeIndex(vi.fn());
	const channel = calls[0].channel!;
	await vi.advanceTimersByTimeAsync(9000);
	channel.receive(notice('1'));
	await vi.advanceTimersByTimeAsync(9999);
	expect(channel.signal.aborted).toBe(false);
	receipt.resolve(ack);
	const dispose = await pending;
	expect(vi.getTimerCount()).toBe(0);
	dispose();
});

it('disposes once when cancellation races both initial replies and a buffered notice', async () => {
	vi.useFakeTimers();
	const { files, calls, replies, operations, reportListenerError } = await active();
	const controller = new AbortController();
	const setup = Promise.withResolvers<unknown>();
	const receipt = Promise.withResolvers<unknown>();
	replies.push(
		() => setup.promise,
		() => taken('1'),
		() => receipt.promise,
	);
	const listener = vi.fn();
	const pending = files.subscribeIndex(listener, { signal: controller.signal });
	const channel = calls[0].channel!;
	channel.receive(notice('1'));
	await vi.advanceTimersByTimeAsync(0);
	channel.receive(notice('2'));
	controller.abort();
	await expect(pending).rejects.toMatchObject({ code: 'cancelled' });
	setup.resolve(ack);
	receipt.reject({ v: 1, code: 'revoked' });
	await vi.advanceTimersByTimeAsync(0);
	expect(operations()).toEqual(['subscribeIndex', 'takeIndex', 'ackIndex', 'dispose']);
	expect(listener).not.toHaveBeenCalled();
	expect(reportListenerError).not.toHaveBeenCalled();
	expect(vi.getTimerCount()).toBe(0);
});

it('closes cancelled setup and disposes a late registration', async () => {
	const { files, calls, replies, operations } = await active();
	const controller = new AbortController();
	const acked = Promise.withResolvers<unknown>();
	replies.push(() => acked.promise);
	const listener = vi.fn();
	const pending = files.subscribeIndex(listener, { signal: controller.signal });
	controller.abort();
	await expect(pending).rejects.toMatchObject({ code: 'cancelled' });
	acked.resolve(ack);
	await vi.waitFor(() => expect(operations()).toEqual(['subscribeIndex', 'cancel', 'dispose']));
	calls[0].channel!.receive(notice('1'));
	expect(listener).not.toHaveBeenCalled();
});

it('waits for an initial status after the acknowledgement and stops on end', async () => {
	const { activation, files, calls } = await active();
	const listener = vi.fn();
	const pending = files.subscribeIndex(listener);
	await new Promise((resolve) => setTimeout(resolve, 0));
	const channel = calls[0].channel!;
	expect(listener).not.toHaveBeenCalled();
	channel.receive(notice('1'));
	await pending;
	await activation.end();
	channel.receive(notice('2'));
	expect(channel.signal.aborted).toBe(true);
	expect(listener).toHaveBeenCalledOnce();
});

it('rejects a mismatched channel ID or a transport-reported setup timeout', async () => {
	for (const code of ['unavailable', 'deadline-exceeded']) {
		const { files, calls } = await active();
		const listener = vi.fn();
		const pending = files.subscribeIndex(listener);
		const channel = calls[0].channel!;
		if (code === 'unavailable') {
			channel.receive(notice('1', '2'));
		} else {
			channel.fail({ v: 1, code });
		}
		await expect(pending).rejects.toMatchObject({ code });
		expect(channel.signal.aborted).toBe(true);
		expect(listener).not.toHaveBeenCalled();
	}
});
