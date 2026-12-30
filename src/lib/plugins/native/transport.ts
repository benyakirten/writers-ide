import type { NativeErrorCode, NativeServiceError } from '@writers-ide/plugins/native';
import { rejection } from './replies';

export type Route = 'plugin_activation' | 'plugin_request' | 'plugin_control';

// The transport owns channel registration and signals setup timeout or disconnection.
export type IndexChannel = {
	readonly signal: AbortSignal;
	receive(value: unknown): void;
	fail(reason?: unknown): void;
};

export interface NativePort {
	invoke(route: Route, raw: string, channel?: IndexChannel): Promise<unknown>;
	message(code: NativeErrorCode): string;
	reportListenerError(error: unknown): void;
}

export function failure(port: NativePort, code: NativeErrorCode): NativeServiceError {
	return Object.assign(new Error(port.message(code)), { code });
}

// Only uncertain delivery permits activation recovery. An explicit rejection, even
// `unavailable`, is an answer and never triggers an implicit retry.
export class LostReply extends Error {
	readonly code = 'unavailable';
}

export function rejected(port: NativePort, reason: unknown): NativeServiceError {
	let code: NativeErrorCode;
	try {
		code = rejection(reason);
	} catch {
		return new LostReply(port.message('unavailable'));
	}
	return failure(port, code);
}

const encoder = new TextEncoder();

export function argument(port: NativePort, value: string, limit = 64 * 1024): string {
	if (typeof value !== 'string' || !value.length) {
		throw failure(port, 'invalid-input');
	}
	if (value.length > limit || encoder.encode(value).length > limit) {
		throw failure(port, 'limit-exceeded');
	}
	if (/[\uD800-\uDFFF]/u.test(value)) {
		throw failure(port, 'invalid-input');
	}
	return value;
}

export async function exchange<T>(
	port: NativePort,
	route: Route,
	fields: Record<string, string>,
	decode: (value: unknown) => T,
	channel?: IndexChannel,
): Promise<T> {
	const raw = JSON.stringify({ v: 1, ...fields });
	const limit = route === 'plugin_request' ? 64 * 1024 : 4 * 1024;
	if (raw.length > limit || encoder.encode(raw).length > limit) {
		throw failure(port, 'limit-exceeded');
	}
	let response: unknown;
	try {
		response = await port.invoke(route, raw, channel);
	} catch (reason) {
		throw rejected(port, reason);
	}
	try {
		return decode(response);
	} catch {
		throw new LostReply(port.message('unavailable'));
	}
}
