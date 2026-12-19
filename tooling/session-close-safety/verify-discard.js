const deadline = performance.now() + 5000;
const panel = () => document.querySelector('[data-close-verification]');
async function waitFor(phase) {
	while (performance.now() < deadline) {
		const current = panel()?.dataset.closeVerification;
		if (current === phase) {
			return;
		}
		if (current === 'unavailable') {
			break;
		}
		await new Promise((resolve) => setTimeout(resolve, 50));
	}
	throw new Error('Discard verification phase not observed');
}
await waitFor('ready');
if (!globalThis.__writersIdeVerifyOriginalEditor?.()) {
	throw new Error('Original editable view unavailable before Confirm Discard');
}
const button = panel().querySelector('[data-confirm-discard]');
if (!button) {
	throw new Error('Confirm Discard button unavailable');
}
button.click();
if (globalThis.__writersIdeVerifyAcceptedClose === true) {
	return true;
}
await waitFor('fenced-awaiting');
if (!globalThis.__writersIdeVerifyOriginalEditor?.(false) || panel().querySelector('button')) {
	throw new Error('Expected the same frozen editor with no remaining close actions');
}
return true;
