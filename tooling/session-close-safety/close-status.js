// Fixed opt-in asset. It neither imports application code nor owns cleanup.
(() => {
	const entry = 'tauri://localhost/close-status.html';
	if (globalThis !== globalThis.top || location.href !== entry) {
		return;
	}
	const loadedDocument = document;
	const output = loadedDocument.getElementById('cleanup-status');
	let consumed = false;

	async function readStatus() {
		try {
			const raw = await globalThis.__TAURI_INTERNALS__.invoke('session_close_status', {
				raw: JSON.stringify({ version: 1, operation: { kind: 'connect' } }),
			});
			const reply = JSON.parse(raw);
			const close = reply.body?.state?.close;
			if (reply.version !== 1 || reply.body.kind !== 'connected' || close?.outcome !== 'accepted') {
				throw new Error('Unexpected status reply');
			}
			const labels = {
				pending: 'Workspace cleanup is still pending.',
				failed: 'Workspace cleanup is blocked.',
				complete: 'Host cleanup completed. Native finalization may still be pending.',
			};
			if (!Object.hasOwn(labels, close.host)) {
				throw new Error('Unexpected host barrier');
			}
			output.textContent = labels[close.host];
		} catch {
			output.textContent = 'Cleanup status is unavailable.';
		}
	}

	globalThis.__writersIdeCloseStatusReady = () => {
		if (consumed) {
			return false;
		}
		consumed = true;
		if (
			document !== loadedDocument ||
			location.href !== entry ||
			loadedDocument.readyState !== 'complete' ||
			!output ||
			loadedDocument.getElementById('cleanup-status') !== output
		) {
			return false;
		}
		void readStatus();
		return true;
	};
})();
