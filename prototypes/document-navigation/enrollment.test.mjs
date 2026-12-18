import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { createContext, runInContext } from 'node:vm';

const script = readFileSync(new URL('./assets/enrollment.js', import.meta.url), 'utf8');
const original = '/probe-enrollment.html';
const destination = '/probe-enrollment-destination.html';
const challenge = 'ab'.repeat(16);
const marker = '01'.repeat(16);

function document({ pathname = original, byte = 1, search = '', framed = false, reply } = {}) {
	const reports = [];
	const navigations = [];
	const errors = [];
	const events = new Map();
	const window = {
		addEventListener: (name, callback) => events.set(name, callback),
		__TAURI_INTERNALS__: {
			async invoke(command, { stage, marker }) {
				assert.equal(command, 'observe_document');
				reports.push([stage, marker]);
				return reply?.(stage, marker);
			},
		},
	};
	window.top = framed ? {} : window;
	const context = createContext({
		window,
		location: { pathname, search, hash: '', replace: (target) => navigations.push(target) },
		crypto: { getRandomValues: (bytes) => bytes.fill(byte) },
		console: { error: (error) => errors.push(error) },
	});
	runInContext(script, context);
	return { probe: window.enrollmentProbe, reports, navigations, errors, events };
}

const ready = ['enrollment-ready', marker];
const attempt = ['enrollment-attempt', marker];
const ack = ['enrollment-ack', `${marker}:${challenge}`];

test('startup waits for readiness, matches the private marker, and acknowledges once', async () => {
	const gate = Promise.withResolvers();
	const source = document({
		reply: (stage) => (stage === 'enrollment-ready' ? gate.promise : null),
	});
	const { probe, reports } = source;
	assert.equal(probe.start('enrollment-startup', 'replacement'), undefined);
	assert.equal(probe.receive(marker), undefined);
	const done = probe.start('enrollment-startup', 'original');
	assert.equal(probe.start('enrollment-startup', 'original'), undefined);
	assert.deepEqual(reports, [ready]);
	gate.resolve();
	await done;
	assert.equal(probe.receive('99'.repeat(16)), undefined);
	await probe.receive(marker)(challenge);
	assert.equal(probe.receive(marker), undefined);
	assert.deepEqual(reports, [ready, attempt, ack]);
	assert.deepEqual(source.errors, []);
});

test('early attempt advances only on the exact busy reply and retries once after readiness', async () => {
	for (const refusal of ['enrollment busy', 'other', null]) {
		let attempts = 0;
		const source = document({
			reply(stage) {
				if (stage === 'enrollment-attempt') {
					attempts++;
					if (attempts === 1 && refusal) {
						throw refusal;
					}
				}
			},
		});
		await source.probe.start('enrollment-early', 'original');
		if (refusal === 'enrollment busy') {
			await source.probe.receive(marker)(challenge);
			assert.deepEqual(source.reports, [attempt, ready, attempt, ack]);
			assert.deepEqual(source.errors, []);
		} else {
			assert.deepEqual(source.reports, [attempt]);
			assert.equal(source.probe.receive(marker), undefined);
			assert.equal(source.errors.length, 1);
		}
	}
});

test('duplicate waits for challenge acknowledgement and confirms only the exact rejection', async () => {
	const gate = Promise.withResolvers();
	let attempts = 0;
	const source = document({
		reply(stage) {
			if (stage === 'enrollment-ack') {
				return gate.promise;
			}
			if (stage === 'enrollment-attempt') {
				attempts++;
				if (attempts === 2) {
					throw 'enrollment already used';
				}
			}
		},
	});
	await source.probe.start('enrollment-duplicate', 'original');
	const done = source.probe.receive(marker)(challenge);
	assert.deepEqual(source.reports, [ready, attempt, ack]);
	gate.resolve();
	await done;
	assert.deepEqual(source.reports, [
		ready,
		attempt,
		ack,
		attempt,
		['enrollment-confirm-refusal', marker],
	]);
	assert.deepEqual(source.errors, []);
});

test('replacement navigates before source enrollment and confirms a refusal with a fresh marker', async () => {
	const gate = Promise.withResolvers();
	const source = document({ reply: () => gate.promise });
	const done = source.probe.start('enrollment-replacement', 'original');
	assert.deepEqual(source.reports, [['enrollment-replace', marker]]);
	assert.deepEqual(source.navigations, []);
	gate.resolve();
	await done;
	source.events.get('pagehide')();
	assert.deepEqual(source.navigations, [destination]);
	assert.deepEqual(source.reports, [['enrollment-replace', marker]]);

	for (const refusal of ['enrollment disqualified', 'other', null]) {
		const page = document({
			pathname: destination,
			byte: 2,
			reply(stage) {
				if (stage === 'enrollment-attempt' && refusal) {
					throw refusal;
				}
			},
		});
		assert.equal(page.probe.start('enrollment-startup', 'replacement'), undefined);
		assert.equal(page.probe.start('enrollment-replacement', 'original'), undefined);
		await page.probe.start('enrollment-replacement', 'replacement');
		const fresh = '02'.repeat(16);
		const expected = [['enrollment-attempt', fresh]];
		if (refusal === 'enrollment disqualified') {
			expected.push(['enrollment-confirm-refusal', fresh]);
		}
		assert.deepEqual(page.reports, expected);
		assert.equal(page.errors.length, refusal === 'enrollment disqualified' ? 0 : 1);
		assert.equal(page.probe.receive(fresh), undefined);
	}
});

test('unexpected pagehide prevents delivery and reports uncertainty', async () => {
	const source = document();
	await source.probe.start('enrollment-startup', 'original');
	source.events.get('pagehide')();
	assert.equal(source.probe.receive(marker), undefined);
	assert.deepEqual(source.reports, [ready, attempt, ['enrollment-pagehide', marker]]);
});

test('only exact top-frame embedded entries install an enrollment receiver', () => {
	for (const options of [{ pathname: '/probe.html' }, { search: '?other' }, { framed: true }]) {
		const page = document(options);
		assert.equal(page.probe, undefined);
		assert.deepEqual(page.reports, []);
	}
	for (const path of [original, destination]) {
		const html = readFileSync(new URL(`./assets${path}`, import.meta.url), 'utf8');
		assert.match(html, /<script defer src="enrollment\.js"><\/script>/);
	}
});
