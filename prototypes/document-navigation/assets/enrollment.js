(() => {
	const source = '/probe-enrollment.html';
	const destination = '/probe-enrollment-destination.html';
	const { pathname, search, hash } = location;
	if (
		window !== window.top ||
		search ||
		hash ||
		(pathname !== source && pathname !== destination)
	) {
		return;
	}
	const random = crypto.getRandomValues(new Uint8Array(16));
	const marker = Array.from(random, (byte) => byte.toString(16).padStart(2, '0')).join('');
	const role = pathname === source ? 'original' : 'replacement';
	let started = false;
	let hidden = false;
	let replacing = false;
	let waiting = false;
	let duplicate = false;

	function invoke(stage, value = marker) {
		return window.__TAURI_INTERNALS__.invoke('observe_document', { stage, marker: value });
	}

	async function expectRefusal(reason) {
		try {
			await invoke('enrollment-attempt');
		} catch (error) {
			if (error === reason && !hidden) {
				return;
			}
			throw error;
		}
		throw new Error('Unexpected enrollment admission');
	}

	async function run(mode) {
		if (mode === 'enrollment-replacement') {
			if (role === 'replacement') {
				await expectRefusal('enrollment disqualified');
				await invoke('enrollment-confirm-refusal');
			} else {
				await invoke('enrollment-replace');
				if (!hidden) {
					replacing = true;
					location.replace(destination);
				}
			}
			return;
		}
		if (mode === 'enrollment-early') {
			await expectRefusal('enrollment busy');
		}
		await invoke('enrollment-ready');
		if (!hidden) {
			waiting = true;
			await invoke('enrollment-attempt');
		}
	}

	function start(mode, expectedRole) {
		const positive = ['enrollment-startup', 'enrollment-early', 'enrollment-duplicate'];
		const allowed =
			mode === 'enrollment-replacement' || (role === 'original' && positive.includes(mode));
		if (hidden || started || role !== expectedRole || !allowed) {
			return;
		}
		started = true;
		duplicate = mode === 'enrollment-duplicate';
		return run(mode).catch(console.error);
	}

	async function acknowledge(challenge) {
		if (hidden || !/^[0-9a-f]{32}$/.test(challenge)) {
			return;
		}
		await invoke('enrollment-ack', `${marker}:${challenge}`);
		if (duplicate && !hidden) {
			await expectRefusal('enrollment already used');
			await invoke('enrollment-confirm-refusal');
		}
	}

	function receive(expectedMarker) {
		if (hidden || !waiting || expectedMarker !== marker) {
			return;
		}
		waiting = false;
		return (challenge) => acknowledge(challenge).catch(console.error);
	}

	window.addEventListener('pagehide', () => {
		hidden = true;
		if (!replacing) {
			void invoke('enrollment-pagehide').catch(console.error);
		}
	});
	window.enrollmentProbe = Object.freeze({ start, receive });
})();
