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
	assert.equal(check(true), true);
	assert.equal(
		banner.textContent,
		'Verification: cleanup could not finish. The app did not close.',
	);
	assert.equal(check(false), true);
	assert.equal(check(true), false);
});

test('refuses a missing, covered or invisible banner, changed editor, or close action', () => {
	const changes = [
		({ panel }) => {
			panel.previousElementSibling = null;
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
		({ document }) => {
			document.visibilityState = 'hidden';
		},
		({ state }) => {
			state.action = {};
		},
	];
	for (const change of changes) {
		const testFixture = fixture();
		assert.equal(testFixture.check(true), true);
		change(testFixture);
		assert.equal(testFixture.check(false), false);
	}
});
