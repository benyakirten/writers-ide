import { describe, expect, it, vi } from 'vitest';
import { createSessionStartupReceiver } from './session-startup-receiver';

const CHALLENGE = '1234567890abcdef1234567890abcdef';

function markerOf(enroll: string): string {
	const frame = JSON.parse(enroll);
	return frame.operation.marker;
}

describe('private startup challenge receiver', () => {
	it('does not expose a challenge receiver in a replacement closure', () => {
		const acknowledge = vi.fn();
		const original = createSessionStartupReceiver(window, acknowledge);
		const marker = markerOf(original.enroll);
		const replacement = createSessionStartupReceiver(window, acknowledge);
		expect(marker).toMatch(/^[0-9a-f]{32}$/);
		expect(replacement.receive(marker)).toBeUndefined();
		expect(acknowledge).not.toHaveBeenCalled();

		const deliver = original.receive(marker);
		expect(deliver).toBeDefined();
		deliver?.(CHALLENGE);
		deliver?.(CHALLENGE);
		expect(original.receive(marker)).toBeUndefined();
		expect(acknowledge).toHaveBeenCalledExactlyOnceWith(
			JSON.stringify({
				version: 1,
				operation: { kind: 'acknowledge', marker, challenge: CHALLENGE },
			}),
		);
	});

	it('does not acknowledge a malformed challenge or a revoked continuation', () => {
		const acknowledge = vi.fn();
		const invalid = createSessionStartupReceiver(window, acknowledge);
		const deliverInvalid = invalid.receive(markerOf(invalid.enroll));
		deliverInvalid?.(CHALLENGE.toUpperCase());
		deliverInvalid?.(CHALLENGE);
		const revoked = createSessionStartupReceiver(window, acknowledge);
		const marker = markerOf(revoked.enroll);
		const deliverRevoked = revoked.receive(marker);
		revoked.revoke();
		deliverRevoked?.(CHALLENGE);
		expect(revoked.receive(marker)).toBeUndefined();
		expect(acknowledge).not.toHaveBeenCalled();
	});

	it('refuses a child frame', () => {
		const frame = document.createElement('iframe');
		document.body.append(frame);
		try {
			const target = frame.contentWindow;
			if (!target) {
				throw new Error('Missing test frame');
			}
			expect(() => createSessionStartupReceiver(target, vi.fn())).toThrow('top frame');
		} finally {
			frame.remove();
		}
	});
});
