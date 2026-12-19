import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

const script = readFileSync(new URL('./verify-status-fallback.js', import.meta.url), 'utf8');

function fixture() {
	const state = { sameEditor: true, action: null, hit: true, opacity: '1' };
	const banner = {
		matches: (selector) => selector === '[data-status-show-failure]',
		setAttribute() {},
		getBoundingClientRect: () => ({ left: 0, top: 0, width: 20, height: 20 }),
		contains: (element) => element === banner,
	};
	const panel = {
		querySelector: () => state.action,
		before(element) {
			this.previousElementSibling = element;
		},
	};
	const document = {
		visibilityState: 'visible',
		querySelector: (selector) =>
			selector.includes('confirming-discard') ? panel : panel.previousElementSibling,
		createElement: () => banner,
		elementFromPoint: () => (state.hit ? banner : null),
	};
	const check = runInNewContext(
		`${script}
verifyStatusFallback`,
		{
			document,
			getComputedStyle: () => ({ visibility: 'visible', opacity: state.opacity }),
			__writersIdeVerifyOriginalEditor: (editable) => state.sameEditor && editable === false,
		},
	);
	return { check, state, document, panel, banner };
}

test('installs a labeled banner once and verifies the original frozen editor', () => {
	const { check, banner } = fixture();
	assert.equal(check(true), 'visible');
	assert.equal(
		banner.textContent,
		'Verification: cleanup could not finish. The app did not close.',
	);
	assert.equal(check(false), 'visible');
	assert.equal(check(true), 'banner-invalid');
});

test('waits for document visibility without installing, then installs only once', () => {
	const { check, document, panel } = fixture();
	document.visibilityState = 'hidden';
	assert.equal(check(true), 'page-hidden');
	assert.equal(check(true), 'page-hidden');
	assert.equal(panel.previousElementSibling, undefined);
	document.visibilityState = 'visible';
	assert.equal(check(true), 'visible');
	assert.equal(check(true), 'banner-invalid');
	document.visibilityState = 'hidden';
	assert.equal(check(false), 'page-hidden');
});

test('fails a changed editor even while waiting for document visibility', () => {
	const { check, document, state, panel } = fixture();
	document.visibilityState = 'hidden';
	state.sameEditor = false;
	assert.equal(check(true), 'workspace-invalid');
	assert.equal(panel.previousElementSibling, undefined);
});

test('refuses a missing, altered, covered or invisible banner, changed editor, or close action', () => {
	const changes = [
		({ panel }) => {
			panel.previousElementSibling = null;
		},
		({ banner }) => {
			banner.textContent = 'Different failure message';
		},
		({ state }) => {
			state.hit = false;
		},
		({ state }) => {
			state.opacity = '0';
		},
		({ state }) => {
			state.sameEditor = false;
		},

		({ state }) => {
			state.action = {};
		},
	];
	for (const change of changes) {
		const testFixture = fixture();
		assert.equal(testFixture.check(true), 'visible');
		change(testFixture);
		assert.match(testFixture.check(false), /^(banner|workspace)-invalid$/);
	}
});
