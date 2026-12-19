(() => {
	const entry = 'tauri://localhost/probe-linux-status.html';
	if (globalThis !== globalThis.top || location.href !== entry) {
		return;
	}
	const loadedDocument = document;
	const output = document.getElementById('cleanup-status');
	let phase = 'waiting';
	let attempts = 0;

	function exactDocument() {
		return (
			document === loadedDocument &&
			location.href === entry &&
			document.readyState === 'complete' &&
			output !== null &&
			document.getElementById('cleanup-status') === output
		);
	}

	async function observeConnect() {
		attempts++;
		try {
			await globalThis.__TAURI_INTERNALS__.invoke('observe_document', {
				stage: 'status-connect',
				marker: 'fixture-only',
			});
			if (phase === 'requested') {
				phase = 'observed';
			}
		} catch {
			phase = 'failed';
		}
	}

	globalThis.__probeStatusSnapshot = () => (exactDocument() ? `${phase}:${attempts}` : 'mismatch');
	globalThis.__writersIdeCloseStatusReady = () => {
		if (phase !== 'waiting' || !exactDocument()) {
			phase = 'failed';
			return false;
		}
		phase = 'requested';
		void observeConnect();
		return true;
	};
})();
