import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFile, realpath } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import { assertLifecycleGraph, auditEntryGraph } from './build.mjs';
import {
	LifecycleModel,
	boundedStall,
	generatedText,
	hashText,
} from './frontend/lifecycle-model.mjs';
import {
	MAX_GENERATION,
	VARIANTS,
	REPLACEMENT_VARIANTS,
	boundedText,
	createTransport,
	encodeRequest,
	fixtureConfig,
	generation,
	parseEvent,
	parseStrict,
} from './frontend/lifecycle-transport.mjs';

const document = 'a'.repeat(32);
const attempt = 'b'.repeat(32);
const otherAttempt = 'c'.repeat(32);
const text = generatedText('d'.repeat(32));
function config(variant = 'l03-fast', role = 'workspace') {
	return Object.freeze({
		document,
		variant,
		role,
		automatic: !['l01-window-control', 'l05-stall', 'l04-other-application'].includes(variant),
	});
}
function frame(kind, binding = { generation: '1', attempt }) {
	return { kind, document, ...binding };
}
function request(operation = { kind: 'attach' }) {
	return { document, generation: '0', attempt: null, operation };
}
function deferred() {
	let resolve;
	let reject;
	const promise = new Promise((yes, no) => {
		resolve = yes;
		reject = no;
	});
	return { promise, resolve, reject };
}
async function flush() {
	await new Promise((resolve) => setImmediate(resolve));
}
function harness(variant = 'l03-fast', role = 'workspace', options = {}) {
	const calls = [];
	const errors = [];
	const channels = [];
	let sink;
	let nativeGeneration = role === 'status' ? '7' : '0';
	let nativeAttempt = role === 'status' ? attempt : null;
	let currentAttempt = attempt;
	class FakeChannel {
		constructor() {
			channels.push(this);
		}
	}
	function emit(kind, binding = { generation: nativeGeneration, attempt: nativeAttempt }) {
		sink.onmessage(JSON.stringify(frame(kind, binding)));
	}
	async function invoke(command, args) {
		assert.equal(command, `lifecycle_${role}`);
		assert.deepEqual(Object.keys(args).sort(), ['events', 'raw']);
		assert(args.events instanceof FakeChannel);
		const row = parseStrict(args.raw);
		assert.equal(encodeRequest(row), args.raw);
		calls.push(row);
		const kind = row.operation.kind;
		if (kind === 'attach') {
			sink = args.events;
			return JSON.stringify(
				frame(
					nativeConfig.bootstrap === 'replacement-workspace' ? 'replacement-attached' : 'attached',
					{ generation: nativeGeneration, attempt: nativeAttempt },
				),
			);
		}
		if (options.invoke) {
			const result = await options.invoke(row, { emit, calls });
			if (result !== undefined) {
				return result;
			}
		}
		let replyKind = kind;
		if (kind === 'changed') {
			assert(BigInt(row.generation) > BigInt(nativeGeneration));
			nativeGeneration = row.generation;
			if (nativeAttempt !== null && model.decision) {
				emit('decision');
			}
		} else if (kind === 'close') {
			replyKind = 'close-requested';
			queueMicrotask(() => {
				nativeAttempt = currentAttempt;
				emit('decision');
			});
		} else if (kind === 'cancel') {
			replyKind = 'cancelled';
			emit('cancelled');
			currentAttempt = otherAttempt;
		} else if (kind === 'accept') {
			assert(model.fenced, 'All Accept reports require an actually closed local gate');
			assert.equal(row.attempt, nativeAttempt);
			if (row.generation !== nativeGeneration) {
				throw 'generation mismatch';
			}
			replyKind = 'accepted';
			if (options.cleanup !== false) {
				emit('cleanup');
			}
		}
		return JSON.stringify(frame(replyKind, { generation: row.generation, attempt: row.attempt }));
	}
	const nativeConfig = options.config ?? config(variant, role);
	const transport = createTransport({
		config: nativeConfig,
		invoke,
		Channel: FakeChannel,
		onEvent: (event) => model.event(event),
		onError: (error) => model.fail(error),
	});
	const model = new LifecycleModel({
		config: nativeConfig,
		send: transport.send,
		reportError: (error) => errors.push(error),
		hash: async (value) => createHash('sha256').update(value).digest('hex'),
		...options.model,
	});
	return {
		model,
		calls,
		errors,
		channels,
		emit,
		physicalClose() {
			nativeAttempt = currentAttempt;
			emit('decision');
		},
	};
}
function kinds(h) {
	return h.calls.map((row) => row.operation.kind);
}

function retainedState() {
	return {
		outcome: 'accepted',
		acceptedGeneration: '1',
		host: 'pending',
		drain: 'not-requested',
		destroyed: false,
	};
}
function recoveryHarness(options = {}) {
	let accepts = 0;
	return harness('l02-lost-reply', 'workspace', {
		...options,
		async invoke(row, context) {
			const kind = row.operation.kind;
			if (options.invoke) {
				const result = await options.invoke(row, context);
				if (result !== undefined) {
					return result;
				}
			}
			if (kind === 'accept') {
				accepts++;
				if (accepts === 1) {
					throw 'fixture-accept-reply-withheld';
				}
				return JSON.stringify(
					frame('accepted', { generation: row.generation, attempt: row.attempt }),
				);
			}
			if (kind === 'close-status') {
				return JSON.stringify({ ...frame('close-status'), state: retainedState() });
			}
			if (kind === 'cancel') {
				throw 'accepted close cannot be cancelled';
			}
			if (kind === 'close-recovery-observed') {
				context.emit('cleanup');
			}
		},
	});
}
function hiddenHarness(variant = 'l04-hidden', options = {}) {
	const timer = deferred();
	const durations = [];
	const h = harness(variant, 'workspace', {
		...options,
		invoke(row, context) {
			if (options.invoke) {
				const result = options.invoke(row, context);
				if (result !== undefined) {
					return result;
				}
			}
			if (row.operation.kind === 'hidden-ipc-start') {
				return JSON.stringify(frame('hidden-ipc-started'));
			}
		},
		model: {
			...options.model,
			delay(milliseconds) {
				durations.push(milliseconds);
				return timer.promise;
			},
		},
	});
	return { ...h, timer, durations };
}

test('new private frames remain closed, bounded, canonical and duplicate-free', () => {
	const status = { ...frame('close-status'), state: retainedState() };
	assert.deepEqual(parseEvent(JSON.stringify(status)), status);
	for (const state of [
		{ ...retainedState(), extra: true },
		{ ...retainedState(), outcome: 'unknown' },
		{ ...retainedState(), acceptedGeneration: '01' },
		{ ...retainedState(), acceptedGeneration: '9223372036854775808' },
		{ ...retainedState(), acceptedGeneration: '2' },
		{ ...retainedState(), acceptedGeneration: null },
		{ ...retainedState(), host: 'hidden' },
		{ ...retainedState(), drain: null },
		{ ...retainedState(), destroyed: 'false' },
		{ ...retainedState(), outcome: 'awaiting' },
	]) {
		assert.throws(() => parseEvent(JSON.stringify({ ...status, state })));
	}
	const raw = JSON.stringify(status);
	assert.throws(() =>
		parseEvent(raw.replace('"host":"pending"', '"host":"pending","\\u0068ost":"pending"')),
	);
	assert.throws(() => parseEvent(JSON.stringify({ ...status, state: undefined })));
	assert.throws(() => parseEvent(JSON.stringify({ ...status, attempt: null })));
	assert.throws(() => parseEvent(`${raw}${' '.repeat(4096)}`));
	for (const kind of [
		'close-recovery-observed',
		'hidden-ipc-started',
		'hidden-ipc-complete',
		'hidden-probe-observed',
		'hidden-check-released',
		'operator-switched-application',
	]) {
		assert.equal(parseEvent(JSON.stringify(frame(kind))).kind, kind);
		assert.throws(() => parseEvent(JSON.stringify({ ...frame(kind), state: retainedState() })));
		assert.throws(() =>
			parseEvent(JSON.stringify(frame(kind, { attempt: null, generation: '1' }))),
		);
		assert.throws(() =>
			parseEvent(JSON.stringify(frame(kind)).replace('"generation":"1"', '"generation":"01"')),
		);
	}
	for (const operation of [
		{ kind: 'close-status' },
		{ kind: 'close-recovery-observed', fenced: true },
		{ kind: 'hidden-ipc-start' },
		{ kind: 'hidden-probe-observed', probe: 'timer' },
		{ kind: 'hidden-probe-observed', probe: 'ipc' },
		{ kind: 'operator-switched-application' },
	]) {
		const value = { ...request(operation), attempt, generation: '1' };
		assert.equal(parseStrict(encodeRequest(value)).operation.kind, operation.kind);
		assert.throws(() => encodeRequest(request(operation)));
		assert.throws(() => encodeRequest({ ...value, operation: { ...operation, payload: true } }));
	}
	assert.throws(() =>
		encodeRequest({ ...request({ kind: 'close-recovery-observed', fenced: false }), attempt }),
	);
	assert.throws(() =>
		encodeRequest({ ...request({ kind: 'hidden-probe-observed', probe: 'native' }), attempt }),
	);
	assert.throws(() => parseEvent(JSON.stringify({ ...frame('accepted'), state: retainedState() })));
});

test('L02 recovers the exact retained tuple without reopening edits or repeating cleanup', async () => {
	let consumers = 0;
	let providers = 0;
	const h = recoveryHarness({
		model: {
			consumer: async () => {
				consumers++;
			},
			provider: async () => {
				providers++;
			},
		},
	});
	await h.model.start(text);
	await h.model.automaticTask;
	await h.model.cleanupTask;
	assert.deepEqual(kinds(h), [
		'attach',
		'changed',
		'ready',
		'close',
		'accept',
		'close-status',
		'accept',
		'cancel',
		'close-status',
		'close-recovery-observed',
		'consumer-complete',
		'provider-complete',
	]);
	assert.equal(consumers, 1);
	assert.equal(providers, 1);
	assert.equal(h.model.fenced, true);
	assert.equal(h.model.accepted, true);
	await assert.rejects(h.model.edit('forbidden'), /Mutation gate/);
	assert.throws(() => h.model.accept(), /Accept unavailable/);
	await assert.rejects(h.model.cancel(), /Cancel unavailable/);
	assert.deepEqual(h.errors, []);
	h.emit('cleanup');
	assert.match(h.model.error, /Unexpected recovery cleanup/);
	assert.equal(consumers, 1);
});

test('L02 rejects unexpected acceptance errors, successful initial replies and malformed recovery states', async () => {
	for (const cause of ['transport unavailable', new Error('fixture-accept-reply-withheld')]) {
		const h = recoveryHarness({
			invoke(row) {
				if (row.operation.kind === 'accept') {
					throw cause;
				}
			},
		});
		await h.model.start(text);
		await assert.rejects(h.model.automaticTask);
		assert.equal(h.model.fenced, true);
		assert(!kinds(h).includes('close-status'));
	}
	for (const override of [
		(row) => (row.operation.kind === 'accept' ? JSON.stringify(frame('accepted')) : undefined),
		(row) =>
			row.operation.kind === 'close-status'
				? JSON.stringify({
						...frame('close-status'),
						state: { ...retainedState(), host: 'complete' },
					})
				: undefined,
		(row) =>
			row.operation.kind === 'close-status'
				? JSON.stringify({
						...frame('close-status', { attempt: otherAttempt, generation: '1' }),
						state: retainedState(),
					})
				: undefined,
		(row) => {
			if (row.operation.kind === 'cancel') {
				throw 'unexpected refusal';
			}
		},
		(row) => (row.operation.kind === 'cancel' ? JSON.stringify(frame('cancelled')) : undefined),
	]) {
		const h = recoveryHarness({ invoke: override });
		await h.model.start(text);
		await assert.rejects(h.model.automaticTask);
		assert.equal(h.model.fenced, true);
		assert(!kinds(h).includes('close-recovery-observed'));
		assert.equal(h.model.cleanupTask, null);
	}
});

test('L02 rejects premature cleanup and changed second close-status state', async () => {
	let reads = 0;
	const h = recoveryHarness({
		invoke(row) {
			if (row.operation.kind === 'close-status') {
				reads++;
				if (reads === 2) {
					return JSON.stringify({
						...frame('close-status'),
						state: { ...retainedState(), drain: 'pending' },
					});
				}
			}
		},
	});
	await h.model.start(text);
	await assert.rejects(h.model.automaticTask, /Retained close state/);
	assert(!kinds(h).includes('close-recovery-observed'));
	h.emit('cleanup');
	assert.match(h.model.error, /Unexpected recovery cleanup/);
	assert.equal(h.model.cleanupTask, null);
});

for (const order of ['timer-first', 'ipc-first']) {
	test(`L04 ${order} awaits independent probes and native release before consumer/provider`, async () => {
		const orderLog = [];
		const h = hiddenHarness('l04-hidden', {
			model: {
				consumer: async () => {
					orderLog.push('consumer');
				},
				provider: async () => {
					orderLog.push('provider');
				},
			},
		});
		await h.model.start(text);
		await h.model.automaticTask;
		await flush();
		assert.deepEqual(h.durations, [60000]);
		assert.equal(kinds(h).filter((kind) => kind === 'hidden-ipc-start').length, 1);
		assert(!kinds(h).includes('hidden-probe-observed'));
		if (order === 'timer-first') {
			h.timer.resolve();
		} else {
			h.emit('hidden-ipc-complete');
		}
		await flush();
		assert.deepEqual(
			h.calls
				.filter((row) => row.operation.kind === 'hidden-probe-observed')
				.map((row) => row.operation.probe),
			[order === 'timer-first' ? 'timer' : 'ipc'],
		);
		assert.deepEqual(orderLog, []);
		if (order === 'timer-first') {
			h.emit('hidden-ipc-complete');
		} else {
			h.timer.resolve();
		}
		await flush();
		assert.equal(h.calls.filter((row) => row.operation.kind === 'hidden-probe-observed').length, 2);
		assert.deepEqual(orderLog, []);
		h.emit('hidden-check-released');
		await h.model.cleanupTask;
		assert.deepEqual(orderLog, ['consumer', 'provider']);
		assert.deepEqual(h.errors, []);
	});
}

test('L04 manual decision never starts acceptance or probes automatically', async () => {
	const h = hiddenHarness('l04-other-application');
	await h.model.start(text);
	await h.model.automaticTask;
	assert(h.model.decision);
	assert.equal(h.model.fenced, false);
	assert.deepEqual(h.durations, []);
	assert(!kinds(h).includes('accept'));
	await h.model.accept();
	await flush();
	assert.deepEqual(h.durations, [60000]);
	h.timer.resolve();
	h.emit('hidden-ipc-complete');
	await flush();
	assert(!kinds(h).includes('consumer-complete'));
	assert(!kinds(h).includes('operator-switched-application'));
	h.emit('hidden-check-released');
	await h.model.cleanupTask;
	assert.deepEqual(h.errors, []);
});

test('L04 rejects early, duplicate and foreign-tuple continuation events', async () => {
	for (const kind of ['hidden-ipc-complete', 'hidden-check-released']) {
		const h = hiddenHarness();

		assert.throws(() => h.model.event(frame(kind)), /Unexpected hidden continuation/);
	}
	for (const binding of [
		{ attempt: otherAttempt, generation: '1' },
		{ attempt, generation: '2' },
		{ attempt, generation: '1', document: 'f'.repeat(32) },
	]) {
		const h = hiddenHarness();
		await h.model.start(text);
		await h.model.automaticTask;
		assert.throws(
			() => h.model.event(frame('hidden-ipc-complete', binding)),
			/Unexpected hidden continuation/,
		);
		assert(!kinds(h).includes('hidden-probe-observed'));
	}
	const h = hiddenHarness();
	await h.model.start(text);
	await h.model.automaticTask;
	h.emit('hidden-check-released');
	assert.match(h.model.error, /Early or duplicate hidden release/);
	assert(!kinds(h).includes('consumer-complete'));
	const duplicate = hiddenHarness();
	await duplicate.model.start(text);
	await duplicate.model.automaticTask;
	duplicate.emit('hidden-ipc-complete');
	await flush();
	duplicate.emit('hidden-ipc-complete');
	assert.match(duplicate.model.error, /Duplicate hidden IPC completion/);
	assert(!kinds(duplicate).includes('consumer-complete'));
});

test('manual switch report is explicit, one-shot, status-only and checks the accepted reply tuple', async () => {
	const h = harness('l04-other-application', 'status');
	assert.throws(() => h.model.operatorSwitchedApplication(), /unavailable/);
	await h.model.start();
	assert.deepEqual(kinds(h), ['attach', 'ready']);
	assert.throws(() => h.model.operatorSwitchedApplication(), /unavailable/);
	h.emit('hidden-probes-ready');
	await h.model.operatorSwitchedApplication();
	assert.deepEqual(h.calls.at(-1), {
		document,
		generation: '7',
		attempt,
		operation: { kind: 'operator-switched-application' },
	});
	assert.throws(() => h.model.operatorSwitchedApplication(), /unavailable/);
	const wrongTuple = harness('l04-other-application', 'status', {
		invoke(row) {
			if (row.operation.kind === 'operator-switched-application') {
				return JSON.stringify(frame('operator-switched-application'));
			}
		},
	});
	await wrongTuple.model.start();
	wrongTuple.emit('hidden-probes-ready');
	await assert.rejects(wrongTuple.model.operatorSwitchedApplication(), /tuple mismatch/);
	for (const [variant, role] of [
		['l04-hidden', 'status'],
		['l04-other-application', 'workspace'],
		['l05-stall', 'status'],
	]) {
		const other = harness(variant, role);
		other.model.ready = true;
		assert.throws(() => other.model.operatorSwitchedApplication(), /unavailable/);
		assert.deepEqual(other.calls, []);
	}
});

test('manual status readiness rejects premature, duplicate and foreign notifications', async () => {
	const early = harness('l04-other-application', 'status');
	assert.throws(
		() => early.model.event(frame('hidden-probes-ready', { generation: '7', attempt })),
		/readiness binding or order/,
	);
	for (const binding of [
		{ generation: '8', attempt },
		{ generation: '7', attempt: otherAttempt },
		{ generation: '7', attempt, document: 'f'.repeat(32) },
	]) {
		const h = harness('l04-other-application', 'status');
		await h.model.start();
		h.emit('hidden-probes-ready', binding);
		assert(h.model.error);
		assert.equal(h.model.hiddenProbesReady, false);
		assert.throws(() => h.model.operatorSwitchedApplication(), /unavailable/);
	}
	const duplicate = harness('l04-other-application', 'status');
	await duplicate.model.start();
	duplicate.emit('hidden-probes-ready');
	assert.equal(duplicate.model.hiddenProbesReady, true);
	duplicate.emit('hidden-probes-ready');
	assert.match(duplicate.model.error, /readiness binding or order/);
	assert.throws(() => duplicate.model.operatorSwitchedApplication(), /unavailable/);
});

test('manual readiness may arrive during the Ready invocation without enabling early confirmation', async () => {
	const h = harness('l04-other-application', 'status', {
		invoke(row, { emit }) {
			if (row.operation.kind === 'ready') {
				emit('hidden-probes-ready');
				assert.equal(h.model.ready, false);
				assert.equal(h.model.hiddenProbesReady, true);
				assert.throws(() => h.model.operatorSwitchedApplication(), /unavailable/);
			}
		},
	});
	await h.model.start();
	await h.model.operatorSwitchedApplication();
	assert.deepEqual(h.errors, []);
});

test('L04 missing continuations stay pending and duplicate cleanup never schedules another timer', async () => {
	for (const missing of ['timer', 'ipc']) {
		const h = hiddenHarness();
		await h.model.start(text);
		await h.model.automaticTask;
		if (missing === 'timer') {
			h.emit('hidden-ipc-complete');
		} else {
			h.timer.resolve();
		}
		await flush();
		assert.equal(h.calls.filter((row) => row.operation.kind === 'hidden-probe-observed').length, 1);
		assert(!kinds(h).includes('consumer-complete'));
		h.emit('cleanup');
		assert.match(h.model.error, /Unexpected hidden cleanup/);
		assert.deepEqual(h.durations, [60000]);
		assert.equal(kinds(h).filter((kind) => kind === 'hidden-ipc-start').length, 1);
	}
});

test('L04 rejects failed or mismatched immediate IPC and probe replies without cleanup completion', async () => {
	for (const operation of ['hidden-ipc-start', 'hidden-probe-observed']) {
		for (const failure of ['reject', 'tuple']) {
			const h = hiddenHarness('l04-hidden', {
				invoke(row) {
					if (row.operation.kind !== operation) {
						return undefined;
					}
					if (failure === 'reject') {
						throw 'unexpected transport failure';
					}
					const kind = operation === 'hidden-ipc-start' ? 'hidden-ipc-started' : operation;
					return JSON.stringify(frame(kind, { generation: '1', attempt: otherAttempt }));
				},
			});
			await h.model.start(text);
			await h.model.automaticTask;
			if (operation === 'hidden-probe-observed') {
				h.timer.resolve();
			}
			await assert.rejects(h.model.cleanupTask);
			assert(!kinds(h).includes('consumer-complete'));
			assert(!kinds(h).includes('provider-complete'));
		}
	}
});

test('strict closed frames reject missing null, unknown fields/kinds, duplicate escaped keys and invalid counters', () => {
	assert.equal(parseEvent(JSON.stringify(frame('decision'))).attempt, attempt);
	assert.equal(parseStrict('{"a":"quoted \\\" key", "b":1}').b, 1);
	for (const raw of [
		'{"a":1,"a":2}',
		'{"a":1,"\\u0061":2}',
		JSON.stringify({ ...frame('decision'), extra: true }),
		JSON.stringify({ ...frame('decision'), attempt: undefined }),
		JSON.stringify(frame('native-drain')),
		JSON.stringify(frame('decision', { generation: '01', attempt })),
		' '.repeat(4097),
	]) {
		assert.throws(() => parseEvent(raw));
	}
	for (const value of [
		'',
		'00',
		'-1',
		'+1',
		'1.0',
		'1e3',
		' 1',
		1,
		'9223372036854775808',
		'18446744073709551615',
	]) {
		assert.throws(() => generation(value));
	}
	assert.equal(generation('0'), '0');
	assert.equal(generation(MAX_GENERATION.toString()), MAX_GENERATION.toString());
	assert.throws(() => encodeRequest({ ...request(), attempt: undefined }));
	assert.throws(() => encodeRequest({ ...request(), version: 1 }));
	for (const operation of [
		{ kind: 'force' },
		{ kind: 'attach', role: 'workspace' },
		{ kind: 'accept', fenced: false },
		{ kind: 'changed', hash: 'e'.repeat(64), sentinel: text },
	]) {
		assert.throws(() => encodeRequest(request(operation)));
	}
});

test('both raw envelope and UTF-8 text limits count actual encoded bytes and escapes', () => {
	assert.equal(boundedText('x'.repeat(4096)).length, 4096);
	assert.throws(() => boundedText('é'.repeat(2049)));
	assert.throws(() => boundedText('😀'.repeat(1025)));
	// An apparently short field can serialize as many escaped bytes. Closed fields
	// reject it rather than accepting a truncated or noncanonical request.
	assert.throws(() =>
		encodeRequest(
			request({ kind: 'changed', hash: 'e'.repeat(64), sentinel: '\u0000'.repeat(800) }),
		),
	);
	assert.throws(() => parseStrict(JSON.stringify({ a: '\u0000'.repeat(800) })));
});

test('exact thirteen implemented variants and frozen initial policy', async () => {
	const source = await readFile(
		new URL('./src-tauri/src/lifecycle_fixture/mod.rs', import.meta.url),
		'utf8',
	);
	const implemented = source.match(/pub const IMPLEMENTED:[\s\S]*?= &\[([\s\S]*?)\];/)[1];
	const ids = Array.from(implemented.matchAll(/"([^"]+)"/g), (match) => match[1]);
	assert.deepEqual(
		VARIANTS,
		ids.filter((id) => !REPLACEMENT_VARIANTS.includes(id)),
	);
	assert.deepEqual(VARIANTS, [
		'l01-cancel',
		'l01-stale',
		'l01-window-control',
		'l02-lost-reply',
		'l03-fast',
		'l04-hidden',
		'l04-other-application',
		'l05-failure',
		'l05-pending',
		'l05-stall',
		'l06-front',
		'l06-native',
		'l06-destroy',
	]);
	assert.throws(() =>
		fixtureConfig(
			Object.freeze({ ...config('l04-other-application'), automatic: true }),
			'workspace',
		),
	);
	assert.throws(() => fixtureConfig({ ...config() }, 'workspace'));
	assert.throws(() =>
		fixtureConfig(Object.freeze({ ...config('l05-stall'), automatic: true }), 'workspace'),
	);
	assert.throws(() => fixtureConfig(config(), 'status'));
});

test('SHA-256 uses generated bounded text with a stable per-page nonce, never the IPC payload', async () => {
	assert.equal(generatedText('d'.repeat(32)), text);
	assert.notEqual(generatedText('e'.repeat(32)), text);
	assert.equal(await hashText(text), createHash('sha256').update(text).digest('hex'));
	const h = harness();
	await h.model.start(text);
	await flush();
	assert.deepEqual(kinds(h).slice(0, 4), ['attach', 'changed', 'ready', 'close']);
	assert(h.calls.every((row) => !JSON.stringify(row).includes(text)));
	assert(h.calls.every((row) => !Object.hasOwn(row, 'version')));
	assert.equal(h.calls[1].operation.sentinel, 'generated-lifecycle-text');
	assert.equal(h.channels.filter((channel) => typeof channel.onmessage === 'function').length, 1);
	assert.equal(h.channels.length, h.calls.length);
	assert.deepEqual(h.errors, []);
});

test('L01 Cancel preserves hash, advances generation, obtains a new native attempt then accepts', async () => {
	const h = harness('l01-cancel');
	await h.model.start(text);
	await flush();
	await h.model.automaticTask;
	await h.model.cleanupTask;
	assert.deepEqual(kinds(h), [
		'attach',
		'changed',
		'ready',
		'close',
		'cancel',
		'changed',
		'close',
		'accept',
		'consumer-complete',
		'provider-complete',
	]);
	const changes = h.calls.filter((row) => row.operation.kind === 'changed');
	assert.equal(changes[0].operation.hash, changes[1].operation.hash);
	assert.deepEqual(
		changes.map((row) => row.generation),
		['1', '2'],
	);
	assert.equal(h.calls.find((row) => row.operation.kind === 'accept').attempt, otherAttempt);
	assert.deepEqual(h.errors, []);
});

test('L01 stale updates native generation before sending old fenced Accept, then uses exact fresh decision', async () => {
	const h = harness('l01-stale');
	await h.model.start(text);
	await flush();
	await h.model.automaticTask;
	await h.model.cleanupTask;
	const acceptances = h.calls.filter((row) => row.operation.kind === 'accept');
	assert.deepEqual(
		acceptances.map((row) => [row.generation, row.attempt]),
		[
			['1', attempt],
			['2', attempt],
		],
	);
	assert(kinds(h).indexOf('changed', 2) < kinds(h).indexOf('accept'));
	assert.equal(h.model.staleTestDone, true);
	assert.equal(h.model.accepted, true);
	assert.deepEqual(h.errors, []);
});

test('physical-close case has no synthetic close or automatic decision action; real Cancel/Discard model paths work', async () => {
	const h = harness('l01-window-control');
	await h.model.start(text);
	assert.deepEqual(kinds(h), ['attach', 'changed', 'ready']);
	assert.equal(h.model.decision, null);
	await assert.rejects(h.model.close(), /physical/);
	h.physicalClose();
	await flush();
	assert.throws(() => h.model.accept(), /Cancel the first/);
	assert(!kinds(h).includes('cancel'));
	await h.model.cancel();
	assert.equal(h.model.text, text);
	assert.equal(h.model.fenced, false);
	h.physicalClose();
	await h.model.accept();
	await h.model.cleanupTask;
	assert(!kinds(h).includes('close'));
	assert.equal(h.model.fenced, true);
});

test('Accept synchronously fences all edits, including lost response, and never auto-unlocks', async () => {
	const lost = deferred();
	const h = harness('l01-window-control', 'workspace', {
		invoke: (row) => (row.operation.kind === 'accept' ? lost.promise : undefined),
	});
	await h.model.start(text);
	h.physicalClose();
	await h.model.cancel();
	h.physicalClose();
	const acceptance = h.model.accept();
	assert.equal(h.model.fenced, true);
	const callsBeforeCancel = h.calls.length;
	await assert.rejects(h.model.cancel(), /Cancel unavailable/);
	assert.equal(h.calls.length, callsBeforeCancel);
	assert.equal(h.model.fenced, true);
	await assert.rejects(h.model.edit('blocked'), /Mutation gate/);
	await assert.rejects(h.model.close());
	assert.throws(() => h.model.accept());
	await flush();
	assert.equal(h.model.fenced, true);
	lost.reject('reply lost');
	await assert.rejects(acceptance, /reply lost/);
	assert.equal(h.model.fenced, true);
	await assert.rejects(h.model.cancel(), /Cancel unavailable/);
	assert.equal(h.calls.length, callsBeforeCancel);
	assert.equal(h.model.fenced, true);
	assert.equal(h.model.generation, '2');
});

test('only matching validated Cancel reply unlocks, not channel Cancel or foreign tuple', async () => {
	const h = harness('l01-window-control', 'workspace', {
		invoke: (row) =>
			row.operation.kind === 'cancel'
				? JSON.stringify(frame('cancelled', { generation: row.generation, attempt: otherAttempt }))
				: undefined,
	});
	await h.model.start(text);
	h.physicalClose();
	h.emit('cancelled');
	assert(h.model.decision);
	await assert.rejects(h.model.cancel(), /tuple mismatch/);
	assert.equal(h.model.fenced, true);
	await assert.rejects(h.model.edit(text));
});

test('stale and foreign document/generation/attempt channel events cannot start cleanup', async () => {
	const h = harness('l01-window-control');
	await h.model.start(text);
	h.emit('decision', { generation: '0', attempt });
	h.emit('decision', { generation: '1', attempt, document: 'f'.repeat(32) });
	assert.equal(h.model.decision, null);
	h.physicalClose();
	h.emit('decision', { generation: '1', attempt: otherAttempt });
	assert.equal(h.model.decision.attempt, attempt);
	h.emit('cleanup');
	assert.equal(h.model.cleanupTask, null);
	assert.equal(h.model.fenced, false);
});

test('async consumer completes and reports before provider starts; duplicate cleanup never repeats callbacks', async () => {
	const consumer = deferred();
	const provider = deferred();
	const order = [];
	const h = harness('l03-fast', 'workspace', {
		model: {
			consumer: () => {
				order.push('consumer');
				return consumer.promise;
			},
			provider: () => {
				order.push('provider');
				return provider.promise;
			},
		},
	});
	await h.model.start(text);
	await flush();
	h.emit('cleanup');
	h.emit('cleanup');
	assert.deepEqual(order, ['consumer']);
	assert(!kinds(h).includes('consumer-complete'));
	consumer.resolve();
	await flush();
	assert.deepEqual(order, ['consumer', 'provider']);
	assert(kinds(h).includes('consumer-complete'));
	assert(!kinds(h).includes('provider-complete'));
	provider.resolve();
	await h.model.cleanupTask;
	h.emit('cleanup');
	assert.equal(kinds(h).filter((kind) => kind === 'provider-complete').length, 1);
});

test('cleanup runs on native cleanup even if acceptance reply is still unresolved', async () => {
	const lost = deferred();
	const h = harness('l03-fast', 'workspace', {
		invoke(row, { emit }) {
			if (row.operation.kind === 'accept') {
				emit('cleanup');
				return lost.promise;
			}
		},
	});
	await h.model.start(text);
	await flush();
	await h.model.cleanupTask;
	assert.equal(h.model.accepted, true);
	assert(kinds(h).includes('provider-complete'));
	assert.equal(h.model.fenced, true);
	lost.resolve(JSON.stringify(frame('accepted')));
	await h.model.automaticTask;
});

test('failed awaited consumer reports only cleanup-failed and exposes the error honestly', async () => {
	let providerCalls = 0;
	const h = harness('l05-failure', 'workspace', {
		model: {
			consumer: async () => {
				await Promise.resolve();
				throw new Error('controlled failure');
			},
			provider: async () => {
				providerCalls++;
			},
		},
	});
	await h.model.start(text);
	await flush();
	await h.model.cleanupTask;
	assert(kinds(h).includes('cleanup-failed'));
	assert(!kinds(h).includes('consumer-complete'));
	assert(!kinds(h).includes('provider-complete'));
	assert.equal(providerCalls, 0);
	assert.match(h.model.error, /controlled failure/);
});

test('pending consumer remains unresolved, with no fabricated completion reports', async () => {
	const h = harness('l05-pending');
	await h.model.start(text);
	await flush();
	let finished = false;
	h.model.cleanupTask.then(() => {
		finished = true;
	});
	h.emit('cleanup');
	await flush();
	assert.equal(finished, false);
	assert(!kinds(h).includes('consumer-complete'));
	assert(!kinds(h).includes('cleanup-failed'));
});

test('stall starts in the report turn before its delayed reply, then awaits reply before reporting finished', async () => {
	const started = deferred();
	let ticks = 0;
	let reportInitiated = false;
	let yieldedAfterReport = false;
	const h = harness('l05-stall', 'workspace', {
		invoke(row) {
			if (row.operation.kind === 'stall-started') {
				reportInitiated = true;
				queueMicrotask(() => {
					yieldedAfterReport = true;
				});
				return started.promise;
			}
		},
		model: {
			now: () => {
				assert.equal(reportInitiated, true);
				assert.equal(yieldedAfterReport, false, 'No yield between start report and bounded loop');
				ticks++;
				return (ticks - 1) * 5000;
			},
		},
	});
	await h.model.start(text);
	await flush();
	await h.model.automaticTask;
	assert.equal(ticks, 0, 'The manual decision must not start the CPU stall');
	assert.equal(h.model.fenced, false);
	assert(!kinds(h).includes('accept'));
	assert(!kinds(h).includes('stall-started'));
	await h.model.accept();
	await flush();
	assert.equal(ticks, 4, 'The entire loop runs while the start reply is still unresolved');
	assert.equal(yieldedAfterReport, true);
	assert(!kinds(h).includes('stall-finished'));
	started.resolve(JSON.stringify(frame('stall-started')));
	await flush();
	assert.equal(ticks, 4);
	h.emit('cleanup');
	await flush();
	assert.equal(ticks, 4);
	assert.equal(kinds(h).filter((kind) => kind === 'stall-finished').length, 1);
	assert(!kinds(h).includes('consumer-complete'));
	let cleanupFinished = false;
	h.model.cleanupTask.then(() => {
		cleanupFinished = true;
	});
	await flush();
	assert.equal(cleanupFinished, false);
	assert.throws(() => boundedStall(() => NaN), /clock/i);
	let clock = 2;
	assert.throws(
		() =>
			boundedStall(() => {
				clock--;
				return clock;
			}),
		/backwards/,
	);
});

for (const variant of ['l06-front', 'l06-native', 'l06-destroy']) {
	test(`${variant} reports callbacks without synthesizing native gate release`, async () => {
		const h = harness(variant);
		await h.model.start(text);
		await flush();
		await h.model.cleanupTask;
		assert.deepEqual(kinds(h).slice(-3), ['accept', 'consumer-complete', 'provider-complete']);
		assert.deepEqual(h.errors, []);
	});
}

for (const variant of ['l05-failure', 'l05-pending', 'l05-stall']) {
	test(`${variant} independent status verifies accepted tuple before acknowledging; stall is manual`, async () => {
		const h = harness(variant, 'status');
		await h.model.start();
		if (variant === 'l05-stall') {
			assert.deepEqual(kinds(h), ['attach', 'ready']);
			await h.model.keepWaiting();
		}
		await h.model.keepWaiting();
		assert.deepEqual(kinds(h), ['attach', 'ready', 'keep-waiting', 'keep-waiting-observed']);
		assert(h.calls.slice(1).every((row) => row.attempt === attempt && row.generation === '7'));
	});
}

test('status refuses changed accepted tuple and does not acknowledge a mismatched response', async () => {
	const h = harness('l05-pending', 'status', {
		invoke: (row) =>
			row.operation.kind === 'keep-waiting'
				? JSON.stringify(frame('keep-waiting', { generation: '7', attempt: otherAttempt }))
				: undefined,
	});
	await assert.rejects(h.model.start(), /tuple mismatch/);
	assert(!kinds(h).includes('keep-waiting-observed'));
});

test('malformed asynchronous events surface an error instead of a false success', async () => {
	const h = harness('l01-window-control');
	await h.model.start(text);
	const sink = h.channels[0];
	sink.onmessage('{"kind":"cleanup"}');
	assert.equal(h.errors.length, 1);
	assert.match(h.model.error, /missing field/);
	assert.equal(h.model.cleanupTask, null);
});

test('overflow and oversized edits preserve the last generated document without sending Changed', async () => {
	const h = harness('l01-window-control');
	await h.model.start(text);
	const count = h.calls.length;
	await assert.rejects(h.model.edit('é'.repeat(2049)), /4 KiB/);
	assert.equal(h.model.text, text);
	h.model.generation = MAX_GENERATION.toString();
	await assert.rejects(h.model.edit('new generated text'), /overflow/);
	assert.equal(h.model.text, text);
	assert.equal(h.calls.length, count);
});

test('lost Cancel reply keeps the fence closed; a channel event cannot release it', async () => {
	const lost = deferred();
	const h = harness('l01-window-control', 'workspace', {
		invoke: (row) => (row.operation.kind === 'cancel' ? lost.promise : undefined),
	});
	await h.model.start(text);
	h.physicalClose();
	const cancellation = h.model.cancel();
	assert.equal(h.model.fenced, true);
	h.emit('cancelled');
	await assert.rejects(h.model.edit(text), /Mutation gate/);
	lost.reject('Cancel reply lost');
	await assert.rejects(cancellation, /Cancel reply lost/);
	assert.equal(h.model.fenced, true);
	assert(h.model.decision);
});

test('transport Attach is one-shot and rejected asynchronous consumers reach the error sink', async () => {
	const errors = [];
	const channels = [];
	class Channel {
		constructor() {
			channels.push(this);
		}
	}
	const transport = createTransport({
		config: config(),
		Channel,
		invoke: async () => JSON.stringify(frame('attached', { generation: '0', attempt: null })),
		onEvent: async () => {
			throw new Error('async sink failed');
		},
		onError: (error) => errors.push(error),
	});
	const binding = { generation: '0', attempt: null };
	await assert.rejects(transport.send({ kind: 'ready' }, binding), /Attach required/);
	await transport.send({ kind: 'attach' }, binding);
	await assert.rejects(transport.send({ kind: 'attach' }, binding), /one-shot/);
	channels[0].onmessage(JSON.stringify(frame('decision')));
	await flush();
	assert.match(errors[0].message, /async sink failed/);
});

test('fixed-entry pages expose no functional Force and use only new lifecycle scripts', async () => {
	for (const role of ['workspace', 'status']) {
		const html = await readFile(
			new URL(`./frontend/lifecycle-${role}.html`, import.meta.url),
			'utf8',
		);
		assert(html.includes(`src="./lifecycle-${role}.mjs"`));
		assert(!/<button[^>]*>[^<]*Force/i.test(html));
		assert(!/eval\(|unhide|setInterval/.test(html));
	}
});

test('real SDK core graph allows only its exact bundled tslib runtime helper', async () => {
	const coreUrl = import.meta.resolve('@tauri-apps/api/core');
	const core = await realpath(fileURLToPath(coreUrl));
	const coreSource = await readFile(core, 'utf8');
	const helperImport = coreSource.match(/from ['"](\.\/external\/tslib\/tslib\.es6\.js)['"]/);
	assert(helperImport, 'The installed SDK core must actually import the audited helper');
	const helper = await realpath(fileURLToPath(new URL(helperImport[1], coreUrl)));
	const root = await realpath(
		fileURLToPath(new URL('./frontend/lifecycle-workspace.mjs', import.meta.url)),
	);
	const graphs = {
		'workspace.js': { entry: root, modules: [root], imports: ['core.js'] },
		'core.js': { entry: null, modules: [core], imports: ['runtime.js'] },
		'runtime.js': { entry: null, modules: [helper], imports: [] },
	};
	function getModuleInfo(id) {
		return {
			importedIds: id === root ? [core] : id === core ? [helper] : [],
			dynamicallyImportedIds: [],
		};
	}
	const sourceIds = auditEntryGraph({ graphs, entry: 'workspace.js', getModuleInfo });
	assert.deepEqual([...sourceIds], [root, core, helper]);
	assertLifecycleGraph([helper.replaceAll('/', '\\')]);
	for (const relative of [
		'./event.js',
		'./window.js',
		'./index.js',
		'./external/tslib/tslib.js',
		'./external/tslib/tslib.es6.js.map',
		'./external/tslib/tslib.es6.js/extra.js',
		'./external/other.js',
	]) {
		const forbidden = fileURLToPath(new URL(relative, coreUrl));
		assert.throws(() => assertLifecycleGraph([forbidden]), /Lifecycle imports forbidden/);
		graphs['runtime.js'].modules = [forbidden];
		assert.throws(
			() => auditEntryGraph({ graphs, entry: 'workspace.js', getModuleInfo }),
			/Lifecycle imports forbidden/,
		);
	}
});

test('graph audit rejects old initialization, feature packages and all Svelte dependency paths', () => {
	assertLifecycleGraph([
		'/fixture/frontend/lifecycle-workspace.html',
		'/fixture/frontend/lifecycle-model.mjs',
		'/repo/node_modules/.pnpm/@tauri-apps+api@2/node_modules/@tauri-apps/api/core.js',
		'\u0000vite/modulepreload-polyfill.js',
	]);
	assertLifecycleGraph(['C:\\fixture\\frontend\\lifecycle-status.mjs']);
	for (const id of [
		'/fixture/frontend/manager.mjs',
		'/fixture/frontend/workspace-transport.mjs',
		'/fixture/frontend/probe.mjs',
		'/fixture/frontend/shutdown-model.mjs',
		'/fixture/frontend/enablement-workspace.mjs',
		'/repo/packages-js/basic-menu/index.ts',
		'/repo/src/lib/plugins/component-host.ts',
		'/repo/src/lib/editor/Editor.svelte',
		'/repo/node_modules/svelte/src/internal/client/index.js',
		'/repo/node_modules/.pnpm/svelte@5/node_modules/svelte/index.js',
		'/repo/frontend/lifecycle-bad.svelte',
		'/repo/node_modules/other/index.js',
	]) {
		assert.throws(() => assertLifecycleGraph([id]), /Lifecycle imports forbidden/);
	}
});

test('build audit helper walks static and dynamic transitive source and emitted chunks, including tree-shaken source', () => {
	const root = '/fixture/frontend/lifecycle-workspace.html';
	const helper = '/fixture/frontend/lifecycle-model.mjs';
	const forbidden = '/fixture/frontend/shutdown-model.mjs';
	function run({
		sourceBad = false,
		emittedBad = false,
		missingChunk = false,
		missingSource = false,
	} = {}) {
		const graphs = {
			'entry.js': { entry: root, modules: [root], imports: ['shared.js'] },
			'shared.js': { entry: null, modules: [helper], imports: ['dynamic.js'] },
			'dynamic.js': { entry: null, modules: [emittedBad ? forbidden : helper], imports: [] },
		};
		if (missingChunk) {
			delete graphs['dynamic.js'];
		}
		function getModuleInfo(id) {
			if (missingSource && id === helper) {
				return null;
			}
			return {
				importedIds: id === root ? [helper] : [],
				dynamicallyImportedIds: sourceBad && id === helper ? [forbidden] : [],
			};
		}
		return auditEntryGraph({ graphs, entry: 'entry.js', getModuleInfo });
	}
	assert.equal(run().size, 2);
	assert.throws(() => run({ sourceBad: true }), /forbidden/);
	assert.throws(() => run({ emittedBad: true }), /forbidden/);
	assert.throws(() => run({ missingChunk: true }), /Missing emitted import/);
	assert.throws(() => run({ missingSource: true }), /Missing source module/);
});

function replacementConfig(variant = REPLACEMENT_VARIANTS[0], bootstrap = 'replacement-workspace') {
	return Object.freeze({
		document,
		variant,
		role: bootstrap === 'status' ? 'status' : 'workspace',
		automatic: true,
		bootstrap,
	});
}
function replacementHarness(
	options = {},
	bootstrap = 'replacement-workspace',
	variant = REPLACEMENT_VARIANTS[0],
) {
	const nativeConfig = replacementConfig(variant, bootstrap);
	return harness(variant, nativeConfig.role, { ...options, config: nativeConfig });
}
const zeroBinding = { generation: '0', attempt: null };

test('six replacement configs require exactly five fields and role-matched bootstrap', () => {
	assert.equal(REPLACEMENT_VARIANTS.length, 6);
	for (const variant of REPLACEMENT_VARIANTS) {
		for (const bootstrap of ['initial-workspace', 'replacement-workspace', 'status']) {
			const value = replacementConfig(variant, bootstrap);
			assert.equal(fixtureConfig(value, value.role), value);
			for (const change of [{ automatic: false }, { bootstrap: 'unknown' }, { payload: {} }]) {
				assert.throws(() => fixtureConfig(Object.freeze({ ...value, ...change }), value.role));
			}
			const { bootstrap: _bootstrap, ...missing } = value;
			assert.throws(() => fixtureConfig(Object.freeze(missing), value.role));
		}
		assert.throws(() => fixtureConfig(replacementConfig(variant, 'status'), 'workspace'));
	}
	assert.throws(() =>
		fixtureConfig(Object.freeze({ ...config(), bootstrap: 'initial-workspace' }), 'workspace'),
	);
});

test('replacement messages are closed, canonical, duplicate-free and tuple-bound', () => {
	for (const kind of [
		'replacement-attached',
		'replacement-ready',
		'replacement-start',
		'replacement-status',
	]) {
		const value = frame(
			kind,
			kind === 'replacement-status' ? { generation: '1', attempt } : zeroBinding,
		);
		const raw = JSON.stringify(value);
		assert.deepEqual(parseEvent(raw), value);
		assert.throws(() => parseEvent(JSON.stringify({ ...value, payload: {} })));
		assert.throws(() =>
			parseEvent(raw.replace('"kind":', '"kind":"replacement-start","ki\\u006ed":')),
		);
		assert.throws(() => parseEvent(JSON.stringify({ ...value, generation: '01' })));
		assert.throws(() => parseEvent(`${raw}${' '.repeat(4096)}`));
		if (kind !== 'replacement-status') {
			assert.throws(() => parseEvent(JSON.stringify({ ...value, attempt })));
			assert.throws(() => parseEvent(JSON.stringify({ ...value, generation: '1' })));
		} else {
			assert.throws(() => parseEvent(JSON.stringify({ ...value, attempt: null })));
		}
	}
	assert.doesNotThrow(() => encodeRequest(request({ kind: 'replacement-ready' })));
	assert.throws(() =>
		encodeRequest({ ...request({ kind: 'replacement-ready' }), generation: '1' }),
	);
	assert.throws(() => encodeRequest(request({ kind: 'replacement-ready', payload: {} })));
	for (const kind of ['replacement-start', 'replacement-status', 'reopen', 'quit']) {
		assert.throws(() => encodeRequest(request({ kind })));
	}
});

test('all six replacement pages remain inert without a native grant', async () => {
	for (const variant of REPLACEMENT_VARIANTS) {
		let generated = 0;
		const h = replacementHarness({}, 'replacement-workspace', variant);
		await h.model.start(() => {
			generated++;
			return text;
		});
		assert.deepEqual(kinds(h), ['attach', 'replacement-ready']);
		assert.equal(generated, 0);
		assert.equal(h.model.text, '');
		assert.equal(h.model.generation, '0');
		assert.equal(h.model.ready, false);
		await assert.rejects(h.model.edit(text), /gate/);
		await assert.rejects(h.model.close(), /unavailable/);
		assert.throws(() => h.model.accept(), /unavailable/);
		await assert.rejects(h.model.cancel(), /unavailable/);
		h.emit('cleanup', zeroBinding);
		assert.equal(h.model.cleanupTask, null);
		assert.equal(h.errors.length, 1);
	}
});

test('replacement ready and start grant initialize once with a fresh generation and close binding', async () => {
	const h = replacementHarness();
	let generated = 0;
	await h.model.start(() => {
		generated++;
		return text;
	});
	h.emit('replacement-start', zeroBinding);
	await flush();
	await h.model.initializationTask;
	await h.model.automaticTask;
	await h.model.cleanupTask;
	assert.equal(generated, 1);
	assert.deepEqual(kinds(h), [
		'attach',
		'replacement-ready',
		'changed',
		'ready',
		'close',
		'accept',
		'consumer-complete',
		'provider-complete',
	]);
	const changed = h.calls.find((row) => row.operation.kind === 'changed');
	assert.equal(changed.generation, '1');
	assert.equal(changed.attempt, null);
	const accepted = h.calls.find((row) => row.operation.kind === 'accept');
	assert.equal(accepted.attempt, attempt);
	assert.equal(accepted.generation, '1');
	assert.equal(h.model.fenced, true);
	assert.equal(h.errors.length, 0);
	h.emit('replacement-start', zeroBinding);
	assert.equal(h.errors.length, 1);
	assert.equal(generated, 1);
});

test('grant during replacement-ready reply is retained without early generation', async () => {
	const ready = deferred();
	const h = replacementHarness({
		invoke(row, context) {
			if (row.operation.kind === 'replacement-ready') {
				context.emit('replacement-start', zeroBinding);
				return ready.promise;
			}
		},
	});
	const startup = h.model.start(() => text);
	await flush();
	assert.equal(h.model.replacementStart, true);
	assert.equal(h.model.initialized, false);
	assert.deepEqual(kinds(h), ['attach', 'replacement-ready']);
	ready.resolve(JSON.stringify(frame('replacement-ready', zeroBinding)));
	await startup;
	await h.model.automaticTask;
	await h.model.cleanupTask;
	assert.equal(h.model.generation, '1');
	assert.equal(kinds(h).filter((kind) => kind === 'changed').length, 1);
});

test('failed or wrong ready replies never unlock a retained replacement grant', async () => {
	for (const wrongReply of [false, true]) {
		const ready = deferred();
		const h = replacementHarness({
			invoke(row, context) {
				if (row.operation.kind === 'replacement-ready') {
					context.emit('replacement-start', zeroBinding);
					return ready.promise;
				}
			},
		});
		const startup = h.model.start(() => text);
		const rejected = assert.rejects(startup);
		await flush();
		if (wrongReply) {
			ready.resolve(JSON.stringify(frame('ready', zeroBinding)));
		} else {
			ready.reject(new Error('lost ready reply'));
		}
		await rejected;
		assert.equal(h.model.replacementReadyStage, 'failed');
		assert.equal(h.model.initialized, false);
		await h.model.initializeReplacement();
		await assert.rejects(h.model.edit(text));
		assert.deepEqual(kinds(h), ['attach', 'replacement-ready']);
	}
});

test('premature, foreign and stale replacement grants fail without initialization', async () => {
	const early = replacementHarness();
	assert.throws(
		() => early.model.event(frame('replacement-start', zeroBinding)),
		/binding or order/,
	);
	for (const binding of [
		{ ...zeroBinding, document: 'f'.repeat(32) },
		{ generation: '1', attempt: null },
		{ generation: '0', attempt },
	]) {
		const h = replacementHarness();
		await h.model.start(() => text);
		h.emit('replacement-start', binding);
		assert.equal(h.errors.length, 1);
		assert.equal(h.model.initialized, false);
		assert.deepEqual(kinds(h), ['attach', 'replacement-ready']);
	}
});

test('predecessor status may become read-only during Ready without retargeting authority', async () => {
	const ready = deferred();
	const h = replacementHarness(
		{
			invoke(row, context) {
				if (row.operation.kind === 'ready') {
					context.emit('replacement-status', { generation: '7', attempt });
					return ready.promise;
				}
			},
		},
		'status',
	);
	const startup = h.model.start();
	await flush();
	assert.equal(h.model.statusReadOnly, true);
	assert.equal(h.model.ready, false);
	assert.deepEqual(h.model.binding(), { generation: '7', attempt });
	assert.throws(() => h.model.keepWaiting(), /not ready/);
	ready.resolve(JSON.stringify(frame('ready', { generation: '7', attempt })));
	await startup;
	assert.throws(() => h.model.keepWaiting(), /not ready/);
	assert.deepEqual(kinds(h), ['attach', 'ready']);
	h.emit('replacement-status', { generation: '7', attempt });
	assert.equal(h.errors.length, 1);
	assert.deepEqual(h.model.binding(), { generation: '7', attempt });
});

test('all six initial workspaces use ordinary automatic fresh close decisions', async () => {
	for (const variant of REPLACEMENT_VARIANTS) {
		const h = replacementHarness({}, 'initial-workspace', variant);
		await h.model.start(() => text);
		await h.model.automaticTask;
		await h.model.cleanupTask;
		assert.deepEqual(kinds(h), [
			'attach',
			'changed',
			'ready',
			'close',
			'accept',
			'consumer-complete',
			'provider-complete',
		]);
		assert.equal(h.model.decision.attempt, attempt);
		assert.equal(h.model.decision.generation, '1');
		assert.equal(h.errors.length, 0);
	}
});

test('replacement Accept errors keep the mutation fence closed', async () => {
	const h = replacementHarness({
		cleanup: false,
		invoke(row) {
			if (row.operation.kind === 'accept') {
				throw new Error('accept reply unavailable');
			}
		},
	});
	await h.model.start(() => text);
	h.emit('replacement-start', zeroBinding);
	await h.model.initializationTask;
	await assert.rejects(h.model.automaticTask, /accept reply unavailable/);
	assert.equal(h.model.fenced, true);
	h.emit('cancelled', h.model.binding());
	assert.equal(h.model.fenced, true);
	await assert.rejects(h.model.edit(text), /gate/);
	assert.equal(h.model.cleanupTask, null);
});

test('status revocation during Keep waiting suppresses its later acknowledgement', async () => {
	const waiting = deferred();
	const h = replacementHarness(
		{
			invoke(row, context) {
				if (row.operation.kind === 'keep-waiting') {
					context.emit('replacement-status', { generation: '7', attempt });
					return waiting.promise;
				}
			},
		},
		'status',
	);
	await h.model.start();
	const task = h.model.keepWaiting();
	assert.equal(h.model.statusReadOnly, true);
	waiting.resolve(JSON.stringify(frame('keep-waiting', { generation: '7', attempt })));
	await task;
	assert.deepEqual(kinds(h), ['attach', 'ready', 'keep-waiting']);
	assert.throws(() => h.model.keepWaiting(), /not ready/);
	assert.deepEqual(h.model.binding(), { generation: '7', attempt });
});

test('status rejects early and foreign replacement status without changing its old tuple', async () => {
	const early = replacementHarness({}, 'status');
	assert.throws(() => early.model.event(frame('replacement-status')), /binding or order/);
	for (const binding of [
		{ generation: '8', attempt },
		{ generation: '7', attempt: otherAttempt },
		{ generation: '7', attempt, document: 'f'.repeat(32) },
	]) {
		const h = replacementHarness({}, 'status');
		await h.model.start();
		h.emit('replacement-status', binding);
		assert.equal(h.errors.length, 1);
		assert.equal(h.model.statusReadOnly, false);
		assert.deepEqual(h.model.binding(), { generation: '7', attempt });
	}
});
