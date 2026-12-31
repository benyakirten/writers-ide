import { invoke } from '@tauri-apps/api/core';
import { attachNative, type NativePort } from '../../../../src/lib/plugins/native/adapter';
import { attachment } from '../../../../src/lib/plugins/native/replies';
import { bounded } from '../fixture';
import { check, Failure, raw, wait } from './wire';

export async function confirmOffer(offer: unknown) {
	let credential: string | undefined;
	const port: NativePort = {
		async invoke(route, raw) {
			check(route === 'plugin_activation');
			const reply = await bounded(invoke(route, { raw }));
			if (JSON.parse(raw).op === 'attach') {
				credential = attachment(reply).credential;
			}
			return reply;
		},
		message: (code) => code,
		reportListenerError() {},
	};
	const activation = await attachNative(port, offer);
	await activation.confirm();
	check(credential !== undefined);
	return { credential, activation };
}

export async function denySnapshot(credential: string) {
	try {
		const message = raw(
			{ op: 'snapshotContent', credential, requestId: '1', freshness: 'live' },
			65536,
		);
		await wait(performance.now() + 10_000, () => invoke('plugin_request', { raw: message }));
	} catch (error) {
		check(error instanceof Failure && error.message === 'permission-denied');
		return;
	}
	throw new Error('Unexpected content access');
}
