import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

const source = readFileSync(new URL('./assets/probe-linux-status.js', import.meta.url), 'utf8');

function page(invoke = async () => {}) {
	const element = {};
	const location = { href: 'tauri://localhost/probe-linux-status.html' };
	const document = { readyState: 'complete', getElementById: () => element };
	const calls = [];
	const sandbox = { location, document };
	Object.assign(sandbox, {
		top: sandbox,
		__TAURI_INTERNALS__: {
			invoke(...args) {
				calls.push(args);
				return invoke(...args);
			},
		},
	});
	vm.runInNewContext(source, sandbox);
	return {
		document,
		location,
		calls,
		snapshot: sandbox.__probeStatusSnapshot,
		signal: sandbox.__writersIdeCloseStatusReady,
	};
}

test('the waiting page attempts exactly one observation after the signal', async () => {
	const fixture = page();
	assert.equal(fixture.snapshot(), 'waiting:0');
	assert.equal(fixture.calls.length, 0);
	assert.equal(fixture.signal(), true);
	assert.equal(fixture.snapshot(), 'requested:1');
	await new Promise((resolve) => setImmediate(resolve));
	assert.equal(fixture.snapshot(), 'observed:1');
	const [[command, details]] = fixture.calls;
	assert.equal(command, 'observe_document');
	assert.equal(details.stage, 'status-connect');
	assert.equal(details.marker, 'fixture-only');
	assert.equal(fixture.signal(), false);
	assert.equal(fixture.snapshot(), 'failed:1');
	assert.equal(fixture.calls.length, 1);
});

test('wrong URL, incomplete document and replaced element cannot be retried', () => {
	for (const mismatch of [
		({ location }) => {
			location.href += '#changed';
		},
		({ document }) => {
			document.readyState = 'interactive';
		},
		({ document }) => {
			document.getElementById = () => ({});
		},
	]) {
		const fixture = page();
		const reset = { ...fixture.document };
		const href = fixture.location.href;
		mismatch(fixture);
		assert.equal(fixture.snapshot(), 'mismatch');
		assert.equal(fixture.signal(), false);
		Object.assign(fixture.document, reset);
		fixture.location.href = href;
		assert.equal(fixture.snapshot(), 'failed:0');
		assert.equal(fixture.signal(), false);
		assert.deepEqual(fixture.calls, []);
	}
});

test('rejected observation fails without replay', async () => {
	const fixture = page(async () => {
		throw new Error('refused');
	});
	assert.equal(fixture.signal(), true);
	await new Promise((resolve) => setImmediate(resolve));
	assert.equal(fixture.snapshot(), 'failed:1');
	assert.equal(fixture.signal(), false);
	assert.equal(fixture.calls.length, 1);
});
