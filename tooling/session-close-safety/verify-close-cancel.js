const deadline = performance.now() + 5000;
const panel = () => document.querySelector('[data-close-verification]');
async function waitFor(phase) {
	while (performance.now() < deadline) {
		if (panel()?.dataset.closeVerification === phase) {
			return;
		}
		await new Promise((resolve) => setTimeout(resolve, 50));
	}
	throw new Error('Close verification phase not observed');
}
await waitFor('ready');
if (!globalThis.__writersIdeVerifyOriginalEditor?.()) {
	throw new Error('Original editable view unavailable before Cancel');
}
const button = panel().querySelector('button');
if (!button) {
	throw new Error('Cancel button unavailable');
}
button.click();
await waitFor('idle');
if (!globalThis.__writersIdeVerifyOriginalEditor?.()) {
	throw new Error('Original editable view unavailable after Cancel');
}
return true;
