(() => {
	const childEntry = '/probe-child-frame.html';
	const childDestination = '/probe-child-frame-destination.html';
	const childReady = 'probe-child-destination-ready';
	const path = location.pathname;
	if (path === childDestination) {
		if (window !== window.top) {
			// Custom-scheme origins need not serialize consistently across engines.
			// This negative signal contains no marker or other private data.
			window.parent.postMessage(childReady, '*');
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
	const entries = ['/probe.html', '/probe-replace.html', '/probe-redirect.html', childEntry];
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

	function attemptChildNavigation() {
		const destination = new URL(childDestination, entry).href;
		const frame = document.createElement('iframe');
		frame.hidden = true;
		function reportChildReady(event) {
			if (event.source === frame.contentWindow && event.data === childReady) {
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
		frame.src = destination;
		document.body.append(frame);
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
				attemptChildNavigation();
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
