import assert from 'node:assert/strict';
import { webcrypto } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { setImmediate } from 'node:timers/promises';
import { runInNewContext } from 'node:vm';

const script = readFileSync(new URL('./assets/probe.js', import.meta.url), 'utf8');
const popupClickEntry = '/probe-popup-denial-click.html';
const childEntry = '/probe-child-frame.html';
const cspEntry = '/probe-child-frame-csp.html';
const cspDestination = '/probe-child-frame-csp-destination.html';
const cspReady = 'probe-child-csp-destination-ready';

function createDocument(
	invoke,
	storedMarker,
	pathname = '/probe.html',
	child = false,
	popup = null,
) {
	const clickEntry = pathname === popupClickEntry;
	const frameEntry = pathname === childEntry || pathname === cspEntry;
	const events = new Map();
	const timers = [];
	const errors = [];
	const calls = [];
	const storageReads = [];
	const window = {
		addEventListener: (event, handler) => events.set(event, handler),
		open(url, target) {
			calls.push(['open', url, target]);
			return popup;
		},
		opener: { postMessage: (...args) => calls.push(['openerMessage', ...args]) },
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
	const frameEvents = new Map();
	const frame = {
		contentWindow: {},
		addEventListener: (event, handler) => frameEvents.set(event, handler),
	};
	window.top = child ? {} : window;
	window.parent = { postMessage: (...args) => calls.push(['postMessage', ...args]) };
	const sandbox = {
		window,
		URL,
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
			...(frameEntry || clickEntry ? [] : ['document']),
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
	if (frameEntry) {
		sandbox.document = {
			createElement(tag) {
				assert.equal(tag, 'iframe');
				return frame;
			},
			body: {
				append(element) {
					assert.equal(element, frame);
					assert.equal(frame.hidden, true);
					assert.ok(frameEvents.has('load'));
					assert.ok(events.has('message'));
					assert.equal(events.has('securitypolicyviolation'), pathname === cspEntry);
					calls.push(['appendFrame', frame.src]);
				},
			},
		};
	}
	if (clickEntry) {
		const button = {
			disabled: false,
			addEventListener: (event, handler) => events.set(event, handler),
			removeEventListener: (event) => events.delete(event),
		};
		sandbox.document = {
			elementFromPoint(x, y) {
				assert.deepEqual([x, y], [24, 18]);
				return button;
			},
			getElementById(id) {
				assert.equal(id, 'popup-probe');
				return button;
			},
		};
	}
	runInNewContext(script, sandbox, { timeout: 1000 });
	return { calls, errors, events, storageReads, timers, frame, frameEvents };
}

async function start(document) {
	document.events.get('load')();
	await document.timers.shift()();
}

const popupEntry = '/probe-popup-denial.html';
const popupDestination = '/probe-popup-destination.html';
const popupReady = 'probe-popup-destination-ready';

test('click probe waits for arm and opens synchronously only on a trusted primary click', async () => {
	const arm = Promise.withResolvers();
	const trusted = Promise.withResolvers();
	const document = createDocument(
		(stage) => {
			if (stage === 'arm') {
				return arm.promise;
			}
			if (stage === 'trusted-click') {
				return trusted.promise;
			}
			return Promise.resolve();
		},
		undefined,
		popupClickEntry,
	);
	const attempt = start(document);
	const marker = document.calls[0][1];
	assert.equal(document.events.has('click'), false);
	arm.resolve();
	await attempt;
	assert.deepEqual(document.calls, [
		['arm', marker],
		['click-ready', marker],
	]);
	const click = document.events.get('click');
	click({ isTrusted: false, button: 0, detail: 1 });
	click({ isTrusted: true, button: 0, detail: 0 });
	click({ isTrusted: true, button: 1, detail: 1 });
	assert.equal(document.calls.length, 2);
	assert.deepEqual(document.timers, []);
	click({ isTrusted: true, button: 0, detail: 1 });
	assert.deepEqual(document.calls.slice(2), [
		['open', `tauri://localhost${popupDestination}`, '_blank'],
		['trusted-click', marker],
	]);
	assert.equal(document.events.has('click'), false);
	assert.deepEqual(document.timers, []);
	trusted.resolve();
	await setImmediate();
	document.timers.shift()();
	assert.deepEqual(document.calls.at(-1), ['survived', marker]);
	assert.deepEqual(document.storageReads, []);
});

test('popup attempt uses the fixed destination after arm and null is not denial evidence', async () => {
	const arm = Promise.withResolvers();
	const document = createDocument(() => arm.promise, undefined, popupEntry);
	const attempt = start(document);
	const marker = document.calls[0][1];
	assert.match(marker, /^[a-f0-9]{32}$/);
	assert.deepEqual(document.calls, [['arm', marker]]);
	arm.resolve();
	await attempt;
	assert.deepEqual(document.calls, [
		['arm', marker],
		['open', `tauri://localhost${popupDestination}`, '_blank'],
	]);
	document.timers.shift()();
	assert.deepEqual(document.calls.at(-1), ['survived', marker]);
	assert.deepEqual(document.storageReads, []);
});

test('popup readiness from the opened window is negative evidence and pagehide prevents survival', async () => {
	const popup = {};
	const document = createDocument(async () => undefined, undefined, popupEntry, false, popup);
	await start(document);
	const receive = document.events.get('message');
	receive({ source: {}, data: popupReady });
	receive({ source: popup, data: 'other' });
	assert.equal(document.calls.length, 2);
	receive({ source: popup, data: popupReady });
	document.events.get('pagehide')();
	document.timers.shift()();
	assert.deepEqual(document.calls.slice(2), [
		['destination-ready', ''],
		['pagehide', ''],
	]);
});

test('embedded popup destination reports only negative readiness', () => {
	for (const pathname of [popupEntry, popupDestination]) {
		const html = readFileSync(new URL(`./assets${pathname}`, import.meta.url), 'utf8');
		assert.match(html, /<script defer src="probe\.js"><\/script>/);
	}
	const document = createDocument(async () => undefined, undefined, popupDestination);
	assert.deepEqual(document.calls, [
		['openerMessage', popupReady, '*'],
		['destination-ready', ''],
	]);
	assert.equal(document.events.size, 0);
	assert.deepEqual(document.timers, []);
});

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

for (const pathname of [
	'/probe.html',
	'/probe-replace.html',
	'/probe-redirect.html',
	'/probe-child-frame.html',
]) {
	test(`pagehide prevents a survival report on ${pathname}`, async () => {
		const document = createDocument(async () => undefined, undefined, pathname);
		await start(document);
		document.events.get('pagehide')();
		document.timers.shift()();
		assert.deepEqual(document.calls.at(-1), ['pagehide', '']);
		assert.ok(!document.calls.some(([stage]) => stage === 'survived'));
	});
}

const childDestination = '/probe-child-frame-destination.html';
const childReady = 'probe-child-destination-ready';

test('child navigation appends exactly one fixed iframe only after arm acknowledgement', async () => {
	const arm = Promise.withResolvers();
	const document = createDocument(() => arm.promise, undefined, childEntry);
	const attempt = start(document);
	const marker = document.calls[0][1];
	assert.match(marker, /^[a-f0-9]{32}$/);
	assert.deepEqual(document.calls, [['arm', marker]]);
	arm.resolve();
	await attempt;
	assert.deepEqual(document.calls, [
		['arm', marker],
		['appendFrame', `tauri://localhost${childDestination}`],
	]);
	document.timers.shift()();
	assert.deepEqual(document.calls.at(-1), ['survived', marker]);
	assert.deepEqual(document.storageReads, []);
});

test('denied child arm never appends a frame or schedules survival', async () => {
	const denial = new Error('arm denied');
	const document = createDocument(
		async () => {
			throw denial;
		},
		undefined,
		childEntry,
	);
	await start(document);
	assert.deepEqual(
		document.calls.map(([stage]) => stage),
		['arm'],
	);
	assert.deepEqual(document.errors, [denial]);
	assert.deepEqual(document.timers, []);
});

test('child entry forwards destination readiness and actual destination load as negative evidence', async () => {
	const document = createDocument(async () => undefined, undefined, childEntry);
	await start(document);
	const receive = document.events.get('message');
	const load = document.frameEvents.get('load');
	receive({ source: {}, data: childReady });
	receive({ source: document.frame.contentWindow, data: 'other' });
	document.frame.contentDocument = { URL: 'about:blank' };
	load();
	assert.equal(document.calls.length, 2);

	receive({ source: document.frame.contentWindow, data: childReady });
	document.frame.contentDocument.URL = `tauri://localhost${childDestination}`;
	load();
	assert.deepEqual(document.calls.slice(2), [
		['destination-ready', ''],
		['destination-loaded', ''],
	]);
});

test('child destination script reports only readiness; a child entry cannot arm', () => {
	for (const pathname of [childEntry, childDestination]) {
		const html = readFileSync(new URL(`./assets${pathname}`, import.meta.url), 'utf8');
		assert.match(html, /<script defer src="probe\.js"><\/script>/);
	}
	const destination = createDocument(async () => undefined, undefined, childDestination, true);
	assert.deepEqual(destination.calls, [['postMessage', childReady, '*']]);
	assert.equal(destination.events.size, 0);
	assert.deepEqual(destination.timers, []);
	const child = createDocument(async () => undefined, undefined, childEntry, true);
	assert.deepEqual(child.calls, []);
	assert.equal(child.events.size, 0);
	const topDestination = createDocument(async () => undefined, undefined, childDestination);
	assert.deepEqual(topDestination.calls, [['destination-ready', '']]);
});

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

const cspCandidate = `tauri://localhost${cspDestination}`;
const exactViolation = {
	isTrusted: true,
	disposition: 'enforce',
	effectiveDirective: 'frame-src',
	documentURI: `tauri://localhost${cspEntry}`,
	blockedURI: cspCandidate,
};

test('CSP entry requires an attributed enforcement report before reporting original survival', async () => {
	const arm = Promise.withResolvers();
	const enforcement = Promise.withResolvers();
	const document = createDocument(
		(stage) => (stage === 'arm' ? arm.promise : enforcement.promise),
		undefined,
		cspEntry,
	);
	const attempt = start(document);
	const marker = document.calls[0][1];
	assert.deepEqual(document.calls, [['arm', marker]]);
	assert.equal(document.events.has('securitypolicyviolation'), false);
	arm.resolve();
	await attempt;
	assert.deepEqual(document.calls.at(-1), ['appendFrame', cspCandidate]);
	assert.deepEqual(document.timers, []);
	document.events.get('securitypolicyviolation')(exactViolation);
	assert.deepEqual(document.calls.at(-1), ['frame-src-enforced', cspCandidate]);
	assert.deepEqual(document.timers, []);
	enforcement.resolve();
	await setImmediate();
	document.timers.shift()();
	assert.deepEqual(document.calls.at(-1), ['survived', marker]);
	assert.deepEqual(document.storageReads, []);
	assert.deepEqual(document.errors, []);
});

test('CSP entry does not credit synthetic, report-only, unrelated or redacted violations', async () => {
	const document = createDocument(async () => undefined, undefined, cspEntry);
	await start(document);
	const violation = document.events.get('securitypolicyviolation');
	for (const fields of [
		{ isTrusted: false },
		{ disposition: 'report' },
		{ effectiveDirective: 'child-src' },
		{ documentURI: `tauri://localhost${childEntry}` },
		{ blockedURI: '' },
		{ blockedURI: 'tauri://localhost' },
		{ blockedURI: cspDestination },
		{ blockedURI: `${cspCandidate}?other` },
		{ blockedURI: `tauri://localhost${childDestination}` },
	]) {
		violation({ ...exactViolation, ...fields });
	}
	assert.equal(document.calls.length, 2);
	assert.deepEqual(document.timers, []);
});

test('CSP destination readiness and exact load remain negative evidence', async () => {
	for (const pathname of [cspEntry, cspDestination]) {
		const html = readFileSync(new URL(`./assets${pathname}`, import.meta.url), 'utf8');
		assert.match(html, /<script defer src="probe\.js"><\/script>/);
	}
	const destination = createDocument(async () => undefined, undefined, cspDestination, true);
	assert.deepEqual(destination.calls, [['postMessage', cspReady, '*']]);
	const topDestination = createDocument(async () => undefined, undefined, cspDestination);
	assert.deepEqual(topDestination.calls, [['destination-ready', '']]);

	const document = createDocument(async () => undefined, undefined, cspEntry);
	await start(document);
	const receive = document.events.get('message');
	const load = document.frameEvents.get('load');
	receive({ source: {}, data: cspReady });
	receive({ source: document.frame.contentWindow, data: childReady });
	document.frame.contentDocument = { URL: 'about:blank' };
	load();
	assert.equal(document.calls.length, 2);
	receive({ source: document.frame.contentWindow, data: cspReady });
	document.frame.contentDocument.URL = cspCandidate;
	load();
	assert.deepEqual(document.calls.slice(2), [
		['destination-ready', ''],
		['destination-loaded', ''],
	]);
});
