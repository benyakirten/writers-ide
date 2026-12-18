import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { createContext, runInContext } from 'node:vm';

const script = readFileSync(new URL('./assets/continuity.js', import.meta.url), 'utf8');
const challenge = 'ab'.repeat(16);

function loadDocument(replacement, byte, { framed = false, enrollmentReply } = {}) {
	const reports = [];
	const navigations = [];
	const errors = [];
	const events = new Map();
	const window = {
		addEventListener(name, callback) {
			events.set(name, callback);
		},
		__TAURI_INTERNALS__: {
			async invoke(command, { stage, marker }) {
				reports.push({ command, stage, marker });
				if (stage === 'continuity-enroll') {
					return enrollmentReply;
				}
			},
		},
	};
	window.top = framed ? {} : window;
	const context = createContext({
		window,
		console: { error: (error) => errors.push(error) },
		location: {
			pathname: replacement ? '/probe-continuity-destination.html' : '/probe-continuity.html',
			replace: (path) => navigations.push(path),
		},
		crypto: { getRandomValues: (bytes) => bytes.fill(byte) },
	});
	runInContext(script, context);
	return {
		window,
		events,
		reports,
		navigations,
		errors,
		evaluate: (source) => runInContext(source, context),
	};
}

function report(stage, marker) {
	return { command: 'observe_document', stage, marker };
}

test('original closure enrolls once and accepts one challenge with the exact marker', () => {
	const { window, reports, evaluate } = loadDocument(false, 1);
	const marker = '01'.repeat(16);
	window.continuityProbe.announce('replacement');
	assert.deepEqual(reports, []);
	window.continuityProbe.announce('original');
	window.continuityProbe.announce('original');
	assert.deepEqual(Object.keys(window.continuityProbe), ['announce', 'deliver']);
	const delivery = `window.continuityProbe.deliver('${marker}')?.('${challenge}')`;
	evaluate(delivery);
	evaluate(delivery);
	assert.deepEqual(reports, [
		report('continuity-enroll', marker),
		report('continuity-accepted', `${marker}:${challenge}`),
	]);
});

test('replacement navigation waits for enrollment ACK and requests the fixed destination once', async () => {
	const reply = Promise.withResolvers();
	const { window, reports, navigations } = loadDocument(false, 1, {
		enrollmentReply: reply.promise,
	});
	const completion = window.continuityProbe.announce('original', true);
	window.continuityProbe.announce('original', true);
	await Promise.resolve();
	assert.deepEqual(reports, [report('continuity-enroll', '01'.repeat(16))]);
	assert.deepEqual(navigations, []);
	reply.resolve(null);
	await completion;
	assert.deepEqual(navigations, ['/probe-continuity-destination.html']);
});

test('rejected enrollment or a hidden original cannot start replacement', async () => {
	for (const hide of [false, true]) {
		const reply = Promise.withResolvers();
		const source = loadDocument(false, 1, { enrollmentReply: reply.promise });
		const completion = source.window.continuityProbe.announce('original', true);
		if (hide) {
			source.events.get('pagehide')();
			reply.resolve(null);
		} else {
			reply.reject('original enrollment rejected');
		}
		await completion;
		assert.deepEqual(source.navigations, []);
		assert.deepEqual(source.errors, hide ? [] : ['original enrollment rejected']);
	}
});

test('original-only and replacement-document announcements cannot request replacement', async () => {
	for (const [replacement, role, replaceAfterEnrollment] of [
		[false, 'original', false],
		[false, 'original', 'continuity-replacement'],
		[false, 'replacement', true],
		[true, 'replacement', true],
	]) {
		const source = loadDocument(replacement, 1);
		await source.window.continuityProbe.announce(role, replaceAfterEnrollment);
		assert.deepEqual(source.navigations, []);
	}
});

test('fresh replacement refuses the old enrollment without evaluating the challenge argument', () => {
	const original = loadDocument(false, 1);
	original.window.continuityProbe.announce('original');
	original.events.get('pagehide')();
	const oldMarker = original.reports[0].marker;
	const freshMarker = '02'.repeat(16);
	const replacement = loadDocument(true, 2);
	replacement.window.continuityProbe.announce('original');
	assert.deepEqual(replacement.reports, []);
	replacement.window.continuityProbe.announce('replacement');
	replacement.evaluate(`window.continuityProbe.deliver('${oldMarker}')?.(missingChallenge)`);
	replacement.evaluate(`window.continuityProbe.deliver('${freshMarker}')?.(missingChallenge)`);
	assert.deepEqual(replacement.reports, [
		report('continuity-ready', freshMarker),
		report('continuity-refused', freshMarker),
	]);
	original.evaluate(`window.continuityProbe.deliver('${oldMarker}')?.(missingChallenge)`);
	assert.deepEqual(original.reports, [report('continuity-enroll', oldMarker)]);
});

test('child frames do not install the continuity receiver and unannounced documents cannot accept', () => {
	const framed = loadDocument(false, 1, { framed: true });
	assert.equal(framed.window.continuityProbe, undefined);
	const source = loadDocument(false, 1);
	const marker = '01'.repeat(16);
	source.evaluate(`window.continuityProbe.deliver('${marker}')?.(missingChallenge)`);
	assert.deepEqual(source.reports, []);
});
