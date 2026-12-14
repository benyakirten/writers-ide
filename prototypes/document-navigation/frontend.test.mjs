import assert from 'node:assert/strict';
import { webcrypto } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

const script = readFileSync(new URL('./assets/probe.js', import.meta.url), 'utf8');

function createDocument(invoke, storedMarker, pathname = '/probe.html') {
	const events = new Map();
	const timers = [];
	const errors = [];
	const calls = [];
	const storageReads = [];
	const window = {
		addEventListener: (event, handler) => events.set(event, handler),
		__TAURI_INTERNALS__: {
			invoke(command, payload) {
				assert.equal(command, 'observe_document');
				assert.deepEqual(Object.keys(payload).sort(), ['marker', 'stage']);
				const { stage, marker } = payload;
				calls.push([stage, marker]);
				return invoke(stage, marker);
			},
		},
	};
	window.top = window;
	const sandbox = {
		window,
		crypto: webcrypto,
		location: {
			href: `tauri://localhost${pathname}`,
			pathname,
			replace: (url) => calls.push(['replace', url]),
			reload: () => calls.push(['reload']),
		},
		console: { error: (error) => errors.push(error) },
		setTimeout: (callback) => timers.push(callback),
	};
	for (const target of [window, sandbox]) {
		for (const key of [
			'localStorage',
			'sessionStorage',
			'name',
			'indexedDB',
			'caches',
			'document',
			'history',
		]) {
			Object.defineProperty(target, key, {
				get() {
					storageReads.push(key);
					return { getItem: () => storedMarker };
				},
			});
		}
	}
	runInNewContext(script, sandbox, { timeout: 1000 });
	return { calls, errors, events, storageReads, timers };
}

async function start(document) {
	document.events.get('load')();
	await document.timers.shift()();
}

test('only the original closure reports its marker after requesting reload', async () => {
	const document = createDocument(async () => undefined);
	await start(document);
	const marker = document.calls[0][1];
	assert.match(marker, /^[a-f0-9]{32}$/);
	assert.deepEqual(document.calls, [['arm', marker], ['reload']]);
	document.timers.shift()();
	assert.deepEqual(document.calls.at(-1), ['survived', marker]);
	assert.deepEqual(document.storageReads, []);
	assert.deepEqual(document.errors, []);
});

test('the fixed replace entry requests its exact URL and reports the original marker', async () => {
	const document = createDocument(async () => undefined, undefined, '/probe-replace.html');
	await start(document);
	const marker = document.calls[0][1];
	assert.match(marker, /^[a-f0-9]{32}$/);
	assert.deepEqual(document.calls, [
		['arm', marker],
		['replace', 'tauri://localhost/probe-replace.html'],
	]);
	document.timers.shift()();
	assert.deepEqual(document.calls.at(-1), ['survived', marker]);
	assert.deepEqual(document.storageReads, []);
	assert.deepEqual(document.errors, []);
});

test('unknown entry does not register any evidence or navigation work', () => {
	const document = createDocument(async () => undefined, undefined, '/unknown.html');
	assert.equal(document.events.size, 0);
	assert.deepEqual(document.calls, []);
	assert.deepEqual(document.timers, []);
});

test('a replacement starts with a fresh marker and cannot restore the original from storage', async () => {
	const original = createDocument(async () => undefined);
	await start(original);
	const marker = original.calls[0][1];

	const denial = new Error('second arm rejected');
	const replacement = createDocument(async () => {
		throw denial;
	}, marker);
	await start(replacement);
	assert.equal(replacement.calls.length, 1);
	assert.equal(replacement.calls[0][0], 'arm');
	assert.notEqual(replacement.calls[0][1], marker);
	assert.deepEqual(replacement.storageReads, []);
	assert.deepEqual(replacement.errors, [denial]);
	assert.deepEqual(replacement.timers, []);
});

for (const pathname of ['/probe.html', '/probe-replace.html', '/probe-redirect.html']) {
	test(`pagehide prevents a survival report on ${pathname}`, async () => {
		const document = createDocument(async () => undefined, undefined, pathname);
		await start(document);
		document.events.get('pagehide')();
		document.timers.shift()();
		assert.deepEqual(document.calls.at(-1), ['pagehide', '']);
		assert.ok(!document.calls.some(([stage]) => stage === 'survived'));
	});
}

test('the initial redirect is fixed in HTML after original closure setup', async () => {
	const html = readFileSync(new URL('./assets/probe-redirect.html', import.meta.url), 'utf8');
	assert.match(
		html,
		/<script src="probe\.js"><\/script>\s*<meta http-equiv="refresh" content="1; url=\/probe-redirect-destination\.html"\s*\/?>/,
	);
	const document = createDocument(async () => undefined, undefined, '/probe-redirect.html');
	assert.deepEqual(document.calls, []);
	await start(document);
	const marker = document.calls[0][1];
	assert.match(marker, /^[a-f0-9]{32}$/);
	assert.deepEqual(document.calls, [['arm', marker]]);
	document.timers.shift()();
	assert.deepEqual(document.calls, [
		['arm', marker],
		['survived', marker],
	]);
	assert.deepEqual(document.storageReads, []);
});

test('an executed redirect destination reports readiness but cannot arm or report survival', () => {
	const html = readFileSync(
		new URL('./assets/probe-redirect-destination.html', import.meta.url),
		'utf8',
	);
	assert.match(html, /<script defer src="probe\.js"><\/script>/);
	const document = createDocument(
		async () => undefined,
		undefined,
		'/probe-redirect-destination.html',
	);
	assert.deepEqual(document.calls, [['destination-ready', '']]);
	assert.equal(document.events.size, 0);
	assert.deepEqual(document.timers, []);
});
