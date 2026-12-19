import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { setImmediate } from 'node:timers/promises';
import { createContext, runInContext } from 'node:vm';

const source = readFileSync(new URL('./close-status.js', import.meta.url), 'utf8');
const entry = 'tauri://localhost/close-status.html';
const signal = 'globalThis.__writersIdeCloseStatusReady?.() === true';

function page({ href = entry, top = true, invoke } = {}) {
	const output = { textContent: 'Waiting for cleanup status.' };
	const calls = [];
	const context = createContext({
		location: { href },
		document: { getElementById: () => output, readyState: 'complete' },
		__TAURI_INTERNALS__: {
			invoke(command, args) {
				calls.push([command, JSON.parse(args.raw)]);
				return invoke?.();
			},
		},
	});
	runInContext(top ? 'globalThis.top = globalThis' : 'globalThis.top = {}', context);
	runInContext(source, context);
	return { context, output, calls, ready: () => runInContext(signal, context) };
}

test('the fixed main document waits for the signal and connects only once', async () => {
	const view = page({
		invoke: () =>
			JSON.stringify({
				version: 1,
				body: { kind: 'connected', state: { close: { outcome: 'accepted', host: 'pending' } } },
			}),
	});
	assert.deepEqual(view.calls, []);
	assert.equal(view.output.textContent, 'Waiting for cleanup status.');
	assert.equal(view.ready(), true);
	assert.equal(view.ready(), false);
	assert.deepEqual(view.calls, [
		['session_close_status', { version: 1, operation: { kind: 'connect' } }],
	]);
	await Promise.resolve();
	assert.equal(view.output.textContent, 'Workspace cleanup is still pending.');
});

test('wrong frame, URL, document, load state or output reject without IPC', () => {
	for (const view of [page({ top: false }), page({ href: `${entry}#other` })]) {
		assert.equal(view.ready(), false);
		assert.deepEqual(view.calls, []);
	}
	for (const change of [
		(context) => {
			context.location.href = `${entry}?other`;
		},
		(context) => {
			context.document = { ...context.document };
		},
		(context) => {
			context.document.readyState = 'interactive';
		},
		(context) => {
			context.document.getElementById = () => ({});
		},
	]) {
		const view = page();
		change(view.context);
		assert.equal(view.ready(), false);
		view.context.location.href = entry;
		view.context.document.readyState = 'complete';
		view.context.document.getElementById = () => view.output;
		assert.equal(view.ready(), false);
		assert.deepEqual(view.calls, []);
	}
});

test('IPC rejection reports unavailable without retrying', async () => {
	const view = page({
		invoke: async () => {
			throw new Error('IPC disabled');
		},
	});
	assert.equal(view.ready(), true);
	await setImmediate();
	assert.equal(view.output.textContent, 'Cleanup status is unavailable.');
	assert.equal(view.ready(), false);
	assert.equal(view.calls.length, 1);
});
