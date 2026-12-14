(() => {
	if (window !== window.top) {
		return;
	}

	// Rust selects one of these fixed embedded pages, not an IPC or query parameter.
	const path = location.pathname;
	if (path !== '/probe.html' && path !== '/probe-replace.html') {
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

	async function attemptNavigation() {
		try {
			await observe('arm', marker);
			if (hidden || location.href !== entry) {
				return;
			}
			if (path === '/probe-replace.html') {
				location.replace(location.href);
			} else {
				location.reload();
			}
			setTimeout(reportSurvival, 250);
		} catch (error) {
			console.error(error);
		}
	}

	window.addEventListener('pagehide', reportPageHide, { once: true });
	window.addEventListener('load', () => setTimeout(attemptNavigation, 100), { once: true });
})();
