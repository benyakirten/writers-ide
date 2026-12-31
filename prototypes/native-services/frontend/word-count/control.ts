import { ack } from '../../../../src/lib/plugins/native/replies';
import { id, raw, wait } from '../capture/wire';

export interface Receive {
	(message: unknown): Promise<void>;
}

// The injected transport owns a single role's route. Only bind carries a receiver.
export interface Control {
	(message: string, receive?: Receive): Promise<unknown>;
}

export function controls(session: string, send: Control, credential?: string) {
	id(session);
	if (credential !== undefined) {
		id(credential);
	}
	const lifetime = new AbortController();
	const { signal } = lifetime;
	function invoke(op: string, args: object, deadline: number, receive?: Receive) {
		const message = raw({ session, credential, op, ...args });
		// A cancelled pass may still owe its final cleanup to the host.
		return wait(deadline, () => send(message, receive), op === 'abandon' ? undefined : signal);
	}
	async function confirm(op: string, args: object = {}, until = Infinity, receive?: Receive) {
		const deadline = Math.min(until, performance.now() + 2000);
		const reply = await invoke(op, args, deadline, receive);
		ack(reply);
	}
	return { invoke, confirm, signal, stop: (reason?: unknown) => lifetime.abort(reason) };
}
