import { invoke, isTauri } from '@tauri-apps/api/core';
import { createSessionStartupReceiver } from './session-startup-receiver';

const RECEIVER = '__writersIdeSessionStartup';
const STARTUP_TIMEOUT_MS = 10_000;
const TOKEN = /^[0-9a-f]{32}$/;
const UNAVAILABLE = 'Managed workspace startup refused';

type Owner = { service: string; document: string };

function object(value: unknown, keys: string[]): Record<string, unknown> {
	if (!value || typeof value !== 'object' || Array.isArray(value)) {
		throw new Error(UNAVAILABLE);
	}
	const record = value as Record<string, unknown>;
	if (
		Object.keys(record).length !== keys.length ||
		!keys.every((key) => Object.hasOwn(record, key))
	) {
		throw new Error(UNAVAILABLE);
	}
	return record;
}

function reply(raw: string, kind: string): void {
	const value = object(JSON.parse(raw), ['version', 'kind']);
	if (value.version !== 1 || value.kind !== kind) {
		throw new Error(UNAVAILABLE);
	}
}

function readOwner(raw: string, kind: 'attached' | 'state'): Owner {
	const frame = object(JSON.parse(raw), ['version', 'body']);
	const body = object(frame.body, ['kind', 'state']);
	const state = object(body.state, [
		'owner',
		'generation',
		'close',
		'fenced',
		'release',
		'managedStartsAllowed',
		'nativeFinalizationPending',
	]);
	const { service, document } = object(state.owner, ['service', 'document']);
	if (
		frame.version !== 1 ||
		body.kind !== kind ||
		state.generation !== '0' ||
		state.close !== null ||
		state.fenced !== false ||
		state.release !== null ||
		state.managedStartsAllowed !== true ||
		state.nativeFinalizationPending !== false ||
		typeof service !== 'string' ||
		service.length !== 32 ||
		!TOKEN.test(service) ||
		typeof document !== 'string' ||
		document.length !== 32 ||
		!TOKEN.test(document)
	) {
		throw new Error(UNAVAILABLE);
	}
	return { service, document };
}

export async function requireManagedWorkspace(target: Window, signal: AbortSignal): Promise<void> {
	if (!isTauri() || Object.hasOwn(target, RECEIVER)) {
		throw new Error(UNAVAILABLE);
	}
	const lifetime = AbortSignal.any([signal, AbortSignal.timeout(STARTUP_TIMEOUT_MS)]);
	lifetime.throwIfAborted();

	async function call(command: string, raw: string): Promise<string> {
		lifetime.throwIfAborted();
		const result = await invoke<unknown>(command, { raw });
		lifetime.throwIfAborted();
		if (typeof result !== 'string' || result.length > 4096) {
			throw new Error(UNAVAILABLE);
		}
		return result;
	}

	const startup = (raw: string) => call('session_startup_workspace', raw);
	const workspace = (raw: string) => call('session_close_workspace', raw);
	const ack = Promise.withResolvers<string>();
	const receiver = createSessionStartupReceiver(target, (raw) => {
		void startup(raw).then(ack.resolve, ack.reject);
	});
	Object.defineProperty(target, RECEIVER, { value: receiver.receive, configurable: true });

	async function enroll(): Promise<void> {
		for (;;) {
			const raw = await startup(receiver.enroll);
			const value: unknown = JSON.parse(raw);
			if (
				typeof value === 'object' &&
				value !== null &&
				'kind' in value &&
				value.kind === 'refused'
			) {
				const refusal = object(value, ['version', 'kind', 'code']);
				if (refusal.version === 1 && refusal.code === 'busy') {
					await new Promise<void>((resolve) => target.setTimeout(resolve, 50));
					continue;
				}
			}
			reply(raw, 'enrolled');
			return;
		}
	}

	async function attach(): Promise<void> {
		const [, ready] = await Promise.all([enroll(), ack.promise]);
		reply(ready, 'ready');
		const attached = await workspace(JSON.stringify({ version: 1, operation: { kind: 'attach' } }));
		const owner = readOwner(attached, 'attached');
		const current = await workspace(
			JSON.stringify({ version: 1, owner, operation: { kind: 'read' } }),
		);
		const confirmed = readOwner(current, 'state');
		if (confirmed.service !== owner.service || confirmed.document !== owner.document) {
			throw new Error(UNAVAILABLE);
		}
	}

	const stopped = Promise.withResolvers<never>();
	const stop = () => stopped.reject(new Error(UNAVAILABLE));
	lifetime.addEventListener('abort', stop, { once: true });
	try {
		await Promise.race([attach(), stopped.promise]);
	} finally {
		receiver.revoke();
		Reflect.deleteProperty(target, RECEIVER);
		lifetime.removeEventListener('abort', stop);
	}
}
