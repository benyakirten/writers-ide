import { ack, rejection } from '../../../../src/lib/plugins/native/replies';

export const encoder = new TextEncoder();
export const outlineLimit = 2 * 1024 * 1024;
export const chapterLimit = 8 * 1024 * 1024;
export type Mode = 'live' | 'recorded';

export function check(valid: boolean): asserts valid {
	if (!valid) {
		throw new Error('Invalid capture exchange');
	}
}

export function fields(value: unknown, ...keys: string[]): Record<string, unknown> {
	check(typeof value === 'object' && value !== null && !Array.isArray(value));
	const prototype = Object.getPrototypeOf(value);
	check(prototype === Object.prototype || prototype === null);
	const own = Reflect.ownKeys(value);
	check(own.length === keys.length);
	for (const key of keys) {
		const field = Object.getOwnPropertyDescriptor(value, key);
		check(field?.enumerable === true && Object.hasOwn(field, 'value'));
	}
	return value as Record<string, unknown>;
}

export function id(value: unknown): string {
	check(typeof value === 'string' && /^[0-9a-f]{32}$/.test(value));
	return value;
}

export function raw(message: object, limit = 4096) {
	const json = JSON.stringify({ v: 1, ...message });
	const bytes = encoder.encode(json);
	check(bytes.length <= limit);
	return json;
}

export class Failure extends Error {}

export function active(deadline: number, signal?: AbortSignal) {
	if (signal?.aborted) {
		throw new Failure('cancelled');
	}
	if (performance.now() >= deadline) {
		throw new Failure('deadline-exceeded');
	}
}

// Check the clock again on delivery: a busy renderer can delay the timer task.
export async function wait<T>(deadline: number, start: () => Promise<T>, signal?: AbortSignal) {
	active(deadline, signal);
	const stop = Promise.withResolvers<never>();
	const cancel = () => stop.reject(new Failure('cancelled'));
	signal?.addEventListener('abort', cancel, { once: true });
	const timer = setTimeout(
		() => stop.reject(new Failure('deadline-exceeded')),
		Math.ceil(deadline - performance.now()),
	);
	try {
		const value = await Promise.race([start(), stop.promise]);
		active(deadline, signal);
		return value;
	} catch (reason) {
		active(deadline, signal);
		if (reason instanceof Failure) {
			throw reason;
		}
		let code;
		try {
			code = rejection(reason);
		} catch {
			code = 'unavailable';
		}
		throw new Failure(code);
	} finally {
		clearTimeout(timer);
		signal?.removeEventListener('abort', cancel);
	}
}

export function cleanup(send: () => Promise<unknown>) {
	void wait(performance.now() + 10_000, send)
		.then(ack)
		.catch(() => {});
}
