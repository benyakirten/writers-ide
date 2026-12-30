import type { NativeServices } from '@writers-ide/plugins/native';
import { ack, attachment, offer } from './replies';
import { bindServices } from './services';
import { exchange, failure, LostReply, type NativePort } from './transport';

export type { NativePort } from './transport';

export interface NativeActivation {
	readonly services: NativeServices;
	confirm(): Promise<void>;
	end(): Promise<void>;
}

function decodeOffer(port: NativePort, value: unknown) {
	try {
		return offer(value);
	} catch {
		throw failure(port, 'unavailable');
	}
}

async function redeem(
	port: NativePort,
	{ attemptId, ticket }: ReturnType<typeof offer>,
	recover?: () => Promise<unknown>,
): Promise<ReturnType<typeof attachment> & { attemptId: string }> {
	try {
		const result = await exchange(
			port,
			'plugin_activation',
			{ op: 'attach', attemptId, ticket },
			attachment,
		);
		return { attemptId, ...result };
	} catch (error) {
		if (!(error instanceof LostReply)) {
			throw error;
		}
		await exchange(port, 'plugin_activation', { op: 'abandon', attemptId }, ack);
		if (!recover) {
			throw error;
		}
		let replacement: unknown;
		try {
			replacement = await recover();
		} catch {
			throw failure(port, 'unavailable');
		}
		const next = decodeOffer(port, replacement);
		if (next.attemptId === attemptId || next.ticket === ticket) {
			throw failure(port, 'unavailable');
		}
		return redeem(port, next);
	}
}

// Only the host receives this handle. It supplies just `services` to synchronous
// plugin setup, then confirms before publishing or ends on setup failure.
export async function attachNative(
	port: NativePort,
	value: unknown,
	recover?: () => Promise<unknown>,
): Promise<NativeActivation> {
	const binding = await redeem(port, decodeOffer(port, value), recover);
	const { attemptId, credential } = binding;
	const lifetime = new AbortController();
	const services = bindServices(port, binding, lifetime);
	let confirmation: Promise<void> | undefined;
	let ending: Promise<void> | undefined;

	function end(): Promise<void> {
		lifetime.abort();
		ending ??= exchange(port, 'plugin_activation', { op: 'end', credential }, ack);
		return ending;
	}

	async function requestConfirmation(): Promise<void> {
		const fields = { op: 'confirm', attemptId, credential };
		try {
			await exchange(port, 'plugin_activation', fields, ack);
		} catch (error) {
			if (!(error instanceof LostReply) || lifetime.signal.aborted) {
				throw error;
			}
			await exchange(port, 'plugin_activation', fields, ack);
		}
	}

	async function confirmSetup(): Promise<void> {
		const stopped = Promise.withResolvers<never>();
		const revoke = () => stopped.reject(failure(port, 'revoked'));
		lifetime.signal.addEventListener('abort', revoke, { once: true });
		try {
			await Promise.race([requestConfirmation(), stopped.promise]);
		} catch (error) {
			// Stop locally even when the remote cleanup acknowledgement is lost.
			void end().catch(() => {});
			throw error;
		} finally {
			lifetime.signal.removeEventListener('abort', revoke);
		}
		if (lifetime.signal.aborted) {
			throw failure(port, 'revoked');
		}
	}

	return {
		services,
		confirm() {
			if (lifetime.signal.aborted) {
				return Promise.reject(failure(port, 'revoked'));
			}
			confirmation ??= confirmSetup();
			return confirmation;
		},
		end,
	};
}
