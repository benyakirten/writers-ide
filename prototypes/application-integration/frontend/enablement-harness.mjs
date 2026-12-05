import { invoke } from '@tauri-apps/api/core';

// Installed only in the opt-in native fixture branch. This grants no plugin/native authority.
export function installHarness(identity, handle) {
	let occupied = false;
	async function dispatch(id, request) {
		let result;
		if (occupied) {
			result = { ok: false, error: { code: 'campaign-busy', message: 'One native job at a time' } };
		} else {
			occupied = true;
			try {
				result = { ok: true, value: await handle(request) };
			} catch (error) {
				result = {
					ok: false,
					error: {
						code: typeof error?.code === 'string' ? error.code.slice(0, 128) : 'frontend-error',
						message: String(error?.message ?? error).slice(0, 512),
					},
				};
			} finally {
				occupied = false;
			}
		}
		let payload = JSON.stringify({ version: 1, session: identity.session, id, result });
		if (new TextEncoder().encode(payload).byteLength > 1024 * 1024) {
			payload = JSON.stringify({
				version: 1,
				session: identity.session,
				id,
				result: {
					ok: false,
					error: { code: 'encoded-limit', message: 'Campaign result exceeds cap' },
				},
			});
		}
		await invoke('enablement_campaign_report', { payload });
	}
	Object.defineProperty(globalThis, '__enablementHarness', {
		value: Object.freeze({ dispatch }),
		configurable: false,
	});
}
