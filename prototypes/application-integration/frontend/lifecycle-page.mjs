import { Channel, invoke } from '@tauri-apps/api/core';
import { LifecycleModel, generatedText } from './lifecycle-model.mjs';
import { createTransport, fixtureConfig } from './lifecycle-transport.mjs';

export function mountLifecycle(role) {
	const output = document.querySelector('#state');
	const errorOutput = document.querySelector('#error');
	const text = document.querySelector('#generated-text');
	const decision = document.querySelector('#decision');
	const cancel = document.querySelector('#cancel');
	const discard = document.querySelector('#discard');
	const waiting = document.querySelector('#keep-waiting');
	const switched = document.querySelector('#switched-application');
	let model;
	function showError(error) {
		errorOutput.textContent = `Application error: ${error instanceof Error ? error.message : String(error)}`;
	}
	function render(state) {
		output.textContent = `${state.config.variant}: generation ${state.generation}; ${state.fenced ? 'mutation fence closed' : 'mutation fence open'}; ${state.accepted ? 'accepted attempt' : 'not accepted'}. Application reports only. No native completion claim.`;
		if (state.statusReadOnly) {
			output.textContent =
				'Old cleanup finished. Replacement validation remains pending. This status is read-only.';
		} else if (state.replacement && !state.initialized) {
			output.textContent = 'Inert replacement workspace. Waiting for native initialization grant.';
		}
		if (text) {
			text.value = state.text;
			text.disabled =
				state.fenced || state.busy || state.accepted || !state.ready || Boolean(state.error);
		}
		const manualSwitch = state.config.variant === 'l04-other-application';
		const switchInstructions = document.querySelector('#switch-instructions');
		const switchConfirmation = document.querySelector('#switch-confirmation');
		if (switchInstructions) {
			switchInstructions.hidden = !manualSwitch;
		}
		if (switchConfirmation) {
			switchConfirmation.hidden = !manualSwitch;
		}
		if (decision) {
			decision.hidden = !state.decision || state.accepted;
			cancel.disabled =
				!state.decision || state.fenced || state.busy || state.accepted || Boolean(state.error);
			discard.disabled =
				!state.decision ||
				state.busy ||
				state.fenced ||
				Boolean(state.error) ||
				(state.config.variant === 'l01-window-control' && !state.cancelledOnce);
		}
		if (waiting) {
			waiting.disabled =
				!state.ready || state.statusReadOnly || Boolean(state.waitingTask) || Boolean(state.error);
		}
		if (switched) {
			switched.disabled =
				!state.ready ||
				!state.hiddenProbesReady ||
				Boolean(state.switchedTask) ||
				Boolean(state.error);
		}
		if (state.error) {
			showError(state.error);
		}
	}
	function run(action) {
		try {
			Promise.resolve(action()).catch((error) => model.fail(error));
		} catch (error) {
			model.fail(error);
		}
	}
	function editText() {
		const proposed = text.value;
		text.value = model.text;
		run(() => model.edit(proposed));
	}
	function preventFencedInput(event) {
		if (!model.ready || model.fenced || model.busy || model.accepted || model.error) {
			event.preventDefault();
		}
	}
	try {
		const config = fixtureConfig(globalThis.__LIFECYCLE_FIXTURE__, role);
		const transport = createTransport({
			config,
			invoke,
			Channel,
			onEvent: (event) => model.event(event),
			onError: (error) => model.fail(error),
		});
		model = new LifecycleModel({ config, send: transport.send, render, reportError: showError });
		text?.addEventListener('beforeinput', preventFencedInput);
		text?.addEventListener('input', editText);
		cancel?.addEventListener('click', () => run(() => model.cancel()));
		discard?.addEventListener('click', () => run(() => model.accept()));
		waiting?.addEventListener('click', () => run(() => model.keepWaiting()));
		switched?.addEventListener('click', () => run(() => model.operatorSwitchedApplication()));
		function generatePageText() {
			const nonceBytes = crypto.getRandomValues(new Uint8Array(16));
			const nonce = Array.from(nonceBytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
			return generatedText(nonce);
		}
		model.update();
		run(() => model.start(role === 'workspace' ? generatePageText : undefined));
	} catch (error) {
		showError(error);
	}
}
