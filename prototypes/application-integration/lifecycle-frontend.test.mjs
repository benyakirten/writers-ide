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
		automatic: !['l01-window-control', 'l05-stall'].includes(variant),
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
				frame('attached', { generation: nativeGeneration, attempt: nativeAttempt }),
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
	const nativeConfig = config(variant, role);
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

test('exact ten implemented variants and frozen initial policy', async () => {
	const source = await readFile(
		new URL('./src-tauri/src/lifecycle_fixture/mod.rs', import.meta.url),
		'utf8',
	);
	const implemented = source.match(/pub const IMPLEMENTED:[\s\S]*?= &\[([\s\S]*?)\];/)[1];
	const ids = Array.from(implemented.matchAll(/"([^"]+)"/g), (match) => match[1]);
	assert.deepEqual(VARIANTS, ids);
	assert.equal(VARIANTS.length, 10);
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
