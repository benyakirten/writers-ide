import { Channel } from '@tauri-apps/api/core';
import { defaults } from './wire.mjs';

export const TRUSTED_CATALOG_ID =
	'application-integration-enablement-b2-v1:1718103934b71d42ffb58ceff53f4252083911e4a6f27906b148c01d2234ee31';
export const PACKAGE_ID = '@enablement/fixture';
export const instanceKey = (value) =>
	JSON.stringify([
		value.packageId,
		value.componentId,
		value.projectId,
		value.windowId,
		value.openingId,
	]);
export function counter(value) {
	if (
		typeof value !== 'string' ||
		!/^(0|[1-9][0-9]*)$/.test(value) ||
		BigInt(value) > 9223372036854775807n
	) {
		throw new Error('Invalid native counter');
	}
	return BigInt(value);
}
export function decode(raw, cap = 4 * 1024 * 1024) {
	if (typeof raw !== 'string' || new TextEncoder().encode(raw).byteLength > cap) {
		throw new Error('Enablement encoded limit');
	}
	const value = JSON.parse(raw);
	if (!value || typeof value !== 'object' || Array.isArray(value)) {
		throw new Error('Invalid enablement envelope');
	}
	return value;
}
export function control(identity, invoke) {
	let service = null;
	const controlEvents = new Channel();
	return {
		get service() {
			return service;
		},
		async send(operation, events) {
			const payload = JSON.stringify({ version: 1, session: identity.session, service, operation });
			const cap =
				operation.kind === 'observe'
					? 1024 * 1024
					: operation.kind === 'applied'
						? 256 * 1024 + 4096
						: 4096;
			if (new TextEncoder().encode(payload).byteLength > cap) {
				throw new Error('Enablement request limit');
			}
			const value = decode(
				await invoke('enablement_control', { payload, events: events ?? controlEvents }),
			);
			if (operation.kind === 'attach') {
				if (value.catalogId !== TRUSTED_CATALOG_ID || typeof value.service !== 'string') {
					throw new Error('Compiled catalog provenance mismatch');
				}
				service = value.service;
			}
			return value;
		},
	};
}

// Separate native role tests. No caller-selected label/role is sent as authority.
export async function denialCases(identity, invoke, client) {
	const cases = [];
	for (const operation of [
		{ kind: 'review', request: { kind: 'recheck' } },
		{ kind: 'confirm', review: 'not-issued', sequence: '1', consent: true },
		{ kind: 'resourceSave', sequence: '1', expectedRevision: '0', settings: defaults },
	]) {
		let code;
		try {
			await client.send(operation);
		} catch (error) {
			code = error?.code;
		}
		cases.push({
			name: `enablement-${identity.role}-denied-${operation.kind}`,
			ok: code === 'denied',
		});
	}
	return cases;
}
