import type { Dispose } from '@writers-ide/plugins';
import type { FileIndexStatus, NativeServiceError } from '@writers-ide/plugins/native';
import { ack, update } from './replies';
import { exchange, failure, rejected, type IndexChannel, type NativePort } from './transport';

type Registration = {
	identity: { credential: string; requestId: string };
	control: (op: 'cancel' | 'dispose') => void;
	watch: (stop: (reason: 'cancelled' | 'revoked') => void) => Dispose;
};

export function subscribe(
	port: NativePort,
	{ identity, control, watch }: Registration,
	listener: (status: FileIndexStatus) => void,
	lifetime: AbortController,
): Promise<Dispose> {
	const setup = Promise.withResolvers<Dispose>();
	const channel = new AbortController();
	let acknowledged = false;
	let established = false;
	let initial: FileIndexStatus | undefined;
	let latest: FileIndexStatus | undefined;
	const unwatch = watch((reason) => stop(failure(port, reason)));

	function stop(error?: NativeServiceError): void {
		if (channel.signal.aborted) {
			return;
		}
		unwatch();
		channel.abort();
		initial = undefined;
		latest = undefined;
		if (error) {
			setup.reject(error);
		}
		if (error?.code === 'revoked') {
			lifetime.abort();
		} else {
			control(acknowledged ? 'dispose' : 'cancel');
		}
	}

	function report(error: unknown): void {
		try {
			port.reportListenerError(error);
		} catch {
			// A failing diagnostic sink cannot break subscription cleanup.
		}
	}

	function deliver(status: FileIndexStatus): void {
		try {
			// JavaScript listeners may return rejected promises despite the void contract.
			const result = listener(status);
			void Promise.resolve(result).catch(report);
		} catch (error) {
			report(error);
		}
	}

	function establish(): void {
		if (!acknowledged || !initial || channel.signal.aborted) {
			return;
		}
		deliver(initial);
		initial = undefined;
		if (channel.signal.aborted) {
			return;
		}
		established = true;
		if (latest) {
			deliver(latest);
			latest = undefined;
		}
		setup.resolve(() => stop());
	}

	const receiver: IndexChannel = {
		signal: channel.signal,
		receive(value) {
			if (channel.signal.aborted) {
				return;
			}
			let status: FileIndexStatus;
			try {
				status = update(value, identity.requestId);
			} catch {
				stop(failure(port, 'unavailable'));
				return;
			}
			if (established) {
				deliver(status);
			} else if (initial) {
				latest = status;
			} else {
				initial = status;
				establish();
			}
		},
		fail(reason) {
			stop(rejected(port, reason));
		},
	};
	const fields = { op: 'subscribeIndex', ...identity };
	const response = exchange(port, 'plugin_request', fields, ack, receiver);
	void response.then(() => {
		if (channel.signal.aborted) {
			// The earlier cancel may have reached Rust before registration.
			control('dispose');
			return;
		}
		acknowledged = true;
		establish();
	}, stop);
	return setup.promise;
}
