(() => {
	if (window !== window.top) {
		return;
	}
	const destination = '/probe-continuity-destination.html';
	const roles = {
		'/probe-continuity.html': 'original',
		[destination]: 'replacement',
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

	function invoke(stage, value) {
		return window.__TAURI_INTERNALS__.invoke('observe_document', { stage, marker: value });
	}

	function observe(stage, value) {
		void invoke(stage, value).catch(console.error);
	}

	async function enrollThenReplace() {
		await invoke('continuity-enroll', marker);
		if (!hidden) {
			location.replace(destination);
		}
	}

	function announce(expectedRole, replaceAfterEnrollment) {
		if (hidden || announced || role !== expectedRole) {
			return;
		}
		announced = true;
		if (role === 'original' && replaceAfterEnrollment === true) {
			return enrollThenReplace().catch(console.error);
		}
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
