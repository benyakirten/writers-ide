import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { createContext, runInContext } from 'node:vm';

const script = readFileSync(new URL('./assets/continuity.js', import.meta.url), 'utf8');
const challenge = 'ab'.repeat(16);

function loadDocument(replacement, byte, { framed = false } = {}) {
	const reports = [];
	const events = new Map();
	const window = {
		addEventListener(name, callback) {
			events.set(name, callback);
		},
		__TAURI_INTERNALS__: {
			async invoke(command, { stage, marker }) {
				reports.push({ command, stage, marker });
			},
		},
	};
	window.top = framed ? {} : window;
	const context = createContext({
		window,
		console,
		location: {
			pathname: replacement ? '/probe-continuity-destination.html' : '/probe-continuity.html',
		},
		crypto: { getRandomValues: (bytes) => bytes.fill(byte) },
	});
	runInContext(script, context);
	return { window, events, reports, evaluate: (source) => runInContext(source, context) };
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
