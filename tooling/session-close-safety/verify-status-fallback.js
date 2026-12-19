// eslint-disable-next-line no-unused-vars -- The native verification driver appends the call.
function verifyStatusFallback(install) {
	const panel = document.querySelector('[data-close-verification="confirming-discard"]');
	if (
		!panel ||
		panel.querySelector('button') ||
		globalThis.__writersIdeVerifyOriginalEditor?.(false) !== true
	) {
		return false;
	}
	const message = 'Verification: cleanup could not finish. The app did not close.';
	const selector = '[data-status-show-failure]';
	if (install) {
		if (document.querySelector(selector)) {
			return false;
		}
		const banner = document.createElement('p');
		banner.setAttribute('data-status-show-failure', '');
		banner.setAttribute('role', 'alert');
		banner.textContent = message;
		panel.before(banner);
	}
	const banner = panel.previousElementSibling;
	if (
		!banner?.matches(selector) ||
		banner.textContent !== message ||
		document.visibilityState !== 'visible'
	) {
		return false;
	}
	const { left, top, width, height } = banner.getBoundingClientRect();
	const style = getComputedStyle(banner);
	return (
		style.visibility === 'visible' &&
		Number(style.opacity) > 0 &&
		width > 0 &&
		height > 0 &&
		banner.contains(document.elementFromPoint(left + width / 2, top + height / 2))
	);
}
