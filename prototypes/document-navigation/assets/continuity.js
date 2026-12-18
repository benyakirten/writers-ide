(() => {
	if (window !== window.top) {
		return;
	}
	const roles = {
		'/probe-continuity.html': 'original',
		'/probe-continuity-destination.html': 'replacement',
	};
	const role = roles[location.pathname];
	if (!role) {
		return;
	}
	const random = crypto.getRandomValues(new Uint8Array(16));
	const marker = Array.from(random, (byte) => byte.toString(16).padStart(2, '0')).join('');
	let announced = false;
	let attempted = false;
	let hidden = false;

	function observe(stage, value) {
		void window.__TAURI_INTERNALS__
			.invoke('observe_document', { stage, marker: value })
			.catch(console.error);
	}

	function announce(expectedRole) {
		if (hidden || announced || role !== expectedRole) {
			return;
		}
		announced = true;
		observe(role === 'original' ? 'continuity-enroll' : 'continuity-ready', marker);
	}

	function deliver(expectedMarker) {
		if (hidden || !announced || attempted) {
			return;
		}
		attempted = true;
		if (expectedMarker !== marker) {
			observe('continuity-refused', marker);
			return;
		}
		return (challenge) => observe('continuity-accepted', `${marker}:${challenge}`);
	}

	window.addEventListener('pagehide', () => {
		hidden = true;
		if (attempted || role === 'replacement') {
			observe('pagehide', '');
		}
	});
	Object.defineProperty(window, 'continuityProbe', {
		value: Object.freeze({ announce, deliver }),
	});
})();
