const TOKEN = /^[0-9a-f]{32}$/;

// The startup route must install `receive` before sending `enroll`. Native
// delivery must call `receive(marker)?.(challenge)`, not pass both at once.
export function createSessionStartupReceiver(target: Window, acknowledge: (raw: string) => void) {
	if (target !== target.top) {
		throw new Error('Workspace startup requires the top frame');
	}

	const bytes = target.crypto.getRandomValues(new Uint8Array(16));
	const marker = Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
	const enroll = JSON.stringify({ version: 1, operation: { kind: 'enroll', marker } });
	let pending = true;
	let revoked = false;

	function revoke(): void {
		revoked = true;
	}

	function complete(challenge: string): void {
		if (revoked) {
			return;
		}
		revoke();
		if (typeof challenge !== 'string' || challenge.length !== 32 || !TOKEN.test(challenge)) {
			return;
		}
		const raw = JSON.stringify({
			version: 1,
			operation: { kind: 'acknowledge', marker, challenge },
		});
		acknowledge(raw);
	}

	function receive(expectedMarker: string): ((challenge: string) => void) | undefined {
		if (revoked || !pending || expectedMarker !== marker) {
			return;
		}
		pending = false;
		return complete;
	}

	return { enroll, receive, revoke };
}
