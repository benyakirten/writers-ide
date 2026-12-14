(() => {
	const childEntry = '/probe-child-frame.html';
	const cspEntry = '/probe-child-frame-csp.html';
	const childDestination = '/probe-child-frame-destination.html';
	const cspDestination = '/probe-child-frame-csp-destination.html';
	const childReady = 'probe-child-destination-ready';
	const cspReady = 'probe-child-csp-destination-ready';
	const popupClickEntry = '/probe-popup-denial-click.html';
	const popupEntry = '/probe-popup-denial.html';
	const popupDestination = '/probe-popup-destination.html';
	const popupReady = 'probe-popup-destination-ready';
	const path = location.pathname;
	if (path === popupDestination) {
		window.opener?.postMessage(popupReady, '*');
		if (window.__TAURI_INTERNALS__) {
			void observe('destination-ready', '').catch(console.error);
		}
		return;
	}
	if (path === childDestination || path === cspDestination) {
		if (window !== window.top) {
			// Custom-scheme origins need not serialize consistently across engines.
			// This negative signal contains no marker or other private data.
			window.parent.postMessage(path === cspDestination ? cspReady : childReady, '*');
		} else {
			void observe('destination-ready', '').catch(console.error);
		}
		return;
	}
	if (window !== window.top) {
		return;
	}

	// Rust selects one of these fixed embedded pages, not an IPC or query parameter.
	if (path === '/probe-redirect-destination.html') {
		void observe('destination-ready', '').catch(console.error);
		return;
	}
	const entries = [
		'/probe.html',
		'/probe-replace.html',
		'/probe-redirect.html',
		childEntry,
		cspEntry,
		popupEntry,
		popupClickEntry,
	];
	if (!entries.includes(path)) {
		return;
	}

	const random = crypto.getRandomValues(new Uint8Array(16));
	const marker = Array.from(random, (byte) => byte.toString(16).padStart(2, '0')).join('');
	const entry = location.href;
	let hidden = false;

	function observe(stage, value) {
		return window.__TAURI_INTERNALS__.invoke('observe_document', { stage, marker: value });
	}

	function reportPageHide() {
		hidden = true;
		void observe('pagehide', '').catch(console.error);
	}

	function reportSurvival() {
		if (!hidden && location.href === entry) {
			void observe('survived', marker).catch(console.error);
		}
	}

	async function reportFrameEnforcement(event, destination) {
		if (
			!event.isTrusted ||
			event.disposition !== 'enforce' ||
			event.effectiveDirective !== 'frame-src' ||
			event.documentURI !== entry ||
			event.blockedURI !== destination
		) {
			return;
		}
		await observe('frame-src-enforced', event.blockedURI);
		setTimeout(reportSurvival, 250);
	}

	function attemptChildNavigation(useCsp) {
		const candidatePath = useCsp ? cspDestination : childDestination;
		const destination = new URL(candidatePath, entry).href;
		const ready = useCsp ? cspReady : childReady;
		const frame = document.createElement('iframe');
		frame.hidden = true;
		function reportChildReady(event) {
			if (event.source === frame.contentWindow && event.data === ready) {
				void observe('destination-ready', '').catch(console.error);
			}
		}
		function checkChildLoad() {
			// A veto can still fire a frame load event without loading the destination.
			if (frame.contentDocument?.URL === destination) {
				void observe('destination-loaded', '').catch(console.error);
			}
		}
		window.addEventListener('message', reportChildReady);
		frame.addEventListener('load', checkChildLoad);
		if (useCsp) {
			window.addEventListener('securitypolicyviolation', (event) => {
				void reportFrameEnforcement(event, destination).catch(console.error);
			});
		}
		frame.src = destination;
		document.body.append(frame);
	}

	function attemptPopup() {
		let popup;
		function reportPopupReady(event) {
			if (popup && event.source === popup && event.data === popupReady) {
				void observe('destination-ready', '').catch(console.error);
			}
		}
		window.addEventListener('message', reportPopupReady);
		const destination = new URL(popupDestination, entry).href;
		// The returned handle is only used to identify negative readiness evidence.
		popup = window.open(destination, '_blank');
	}

	async function preparePopupClick() {
		const button = document.getElementById('popup-probe');
		// Match the client-area point used by the fixed X11 driver.
		if (!button || document.elementFromPoint(24, 18) !== button) {
			throw new Error('Popup probe button is not at the X11 click point');
		}
		function openOnTrustedClick(event) {
			if (
				!event.isTrusted ||
				event.button !== 0 ||
				event.detail !== 1 ||
				hidden ||
				location.href !== entry
			) {
				return;
			}
			button.disabled = true;
			button.removeEventListener('click', openOnTrustedClick);
			// Do not cross an IPC or timer boundary before using gesture activation.
			attemptPopup();
			void observe('trusted-click', marker)
				.then(() => setTimeout(reportSurvival, 250))
				.catch(console.error);
		}
		button.addEventListener('click', openOnTrustedClick);
		await observe('click-ready', marker);
	}

	async function attemptNavigation() {
		try {
			await observe('arm', marker);
			if (hidden || location.href !== entry) {
				return;
			}
			if (path === '/probe-replace.html') {
				location.replace(location.href);
			} else if (path === '/probe.html') {
				location.reload();
			} else if (path === childEntry) {
				attemptChildNavigation(false);
			} else if (path === cspEntry) {
				attemptChildNavigation(true);
				return;
			} else if (path === popupClickEntry) {
				await preparePopupClick();
				return;
			} else if (path === popupEntry) {
				attemptPopup();
			}
			setTimeout(reportSurvival, 250);
		} catch (error) {
			console.error(error);
		}
	}

	window.addEventListener('pagehide', reportPageHide, { once: true });
	const armDelay = path === '/probe-redirect.html' ? 1750 : 100;
	window.addEventListener('load', () => setTimeout(attemptNavigation, armDelay), { once: true });
})();
