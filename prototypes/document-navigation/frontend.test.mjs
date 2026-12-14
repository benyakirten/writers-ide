import assert from 'node:assert/strict';
import { webcrypto } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

const script = readFileSync(new URL('./assets/probe.js', import.meta.url), 'utf8');

function createDocument(invoke, storedMarker) {
	const events = new Map();
	const timers = [];
	const errors = [];
	const calls = [];
	const storageReads = [];
	const window = {
		addEventListener: (event, handler) => events.set(event, handler),
		__TAURI_INTERNALS__: {
			invoke(command, { stage, marker }) {
				assert.equal(command, 'observe_document');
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
			href: 'tauri://localhost/probe.html',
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

test('pagehide prevents a retained closure from reporting survival', async () => {
	const document = createDocument(async () => undefined);
	await start(document);
	document.events.get('pagehide')();
	document.timers.shift()();
	assert.deepEqual(document.calls.slice(1), [['reload'], ['pagehide', '']]);
});
