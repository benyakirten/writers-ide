import type { Dispose } from '@writers-ide/plugins';
import type { FileIndexStatus, NativeServiceError } from '@writers-ide/plugins/native';
import { ack, notice, taken } from './replies';
import { exchange, failure, rejected, type IndexChannel, type NativePort } from './transport';

const timeoutMs = 10_000;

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
	let registered = false;
	let established = false;
	let initial: FileIndexStatus | undefined;
	let current: string | undefined;
	let next: string | undefined;
	let acknowledging = false;
	let deliveryTimer: ReturnType<typeof setTimeout> | undefined;
	const setupTimer = setTimeout(timeout, timeoutMs);
	const unwatch = watch((reason) => stop(failure(port, reason)));

	function stop(error?: NativeServiceError): void {
		if (channel.signal.aborted) {
			return;
		}
		clearTimeout(setupTimer);
		clearTimeout(deliveryTimer);
		unwatch();
		channel.abort();
		initial = undefined;
		next = undefined;
		if (error && !established) {
			setup.reject(error);
		}
		if (error?.code === 'revoked') {
			lifetime.abort();
		} else {
			// Rust may already have established the registration even if either reply was lost.
			control(registered || acknowledging ? 'dispose' : 'cancel');
		}
	}

	function report(error: unknown): void {
		try {
			port.reportListenerError(error);
		} catch {
			// A failing diagnostic sink cannot break subscription cleanup.
		}
	}

	function fail(error: NativeServiceError): void {
		if (channel.signal.aborted) {
			return;
		}
		stop(error);
		if (established) {
			report(error);
		}
	}

	function timeout(): void {
		fail(failure(port, 'deadline-exceeded'));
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

	function advance(): void {
		if (channel.signal.aborted) {
			return;
		}
		acknowledging = false;
		current = undefined;
		if (next) {
			const deliveryId = next;
			next = undefined;
			void take(deliveryId).catch(fail);
		}
	}

	function establish(): void {
		if (!registered || !initial || channel.signal.aborted) {
			return;
		}
		deliver(initial);
		initial = undefined;
		if (channel.signal.aborted) {
			return;
		}
		established = true;
		setup.resolve(() => stop());
		advance();
	}

	async function take(deliveryId: string): Promise<void> {
		current = deliveryId;
		if (registered && !established) {
			clearTimeout(setupTimer);
		}
		const fields = { ...identity, deliveryId };
		deliveryTimer = setTimeout(timeout, timeoutMs);
		const status = await exchange(port, 'plugin_request', { op: 'takeIndex', ...fields }, (value) =>
			taken(value, identity.requestId, deliveryId),
		);
		clearTimeout(deliveryTimer);
		if (channel.signal.aborted) {
			return;
		}
		// Setup itself depends on the initial receipt. Later receipts wait for the listener.
		if (established) {
			deliver(status);
			if (channel.signal.aborted) {
				return;
			}
		}
		acknowledging = true;
		deliveryTimer = setTimeout(timeout, timeoutMs);
		await exchange(port, 'plugin_control', { op: 'ackIndex', ...fields }, ack);
		clearTimeout(deliveryTimer);
		if (channel.signal.aborted) {
			return;
		}
		if (established) {
			advance();
		} else {
			initial = status;
			establish();
		}
	}

	function receive(value: unknown): void {
		if (channel.signal.aborted) {
			return;
		}
		let deliveryId: string;
		try {
			deliveryId = notice(value, identity.requestId);
		} catch {
			fail(failure(port, 'unavailable'));
			return;
		}
		if (!current) {
			void take(deliveryId).catch(fail);
		} else if (acknowledging && !next && deliveryId !== current) {
			next = deliveryId;
		} else {
			fail(failure(port, 'unavailable'));
		}
	}

	const receiver: IndexChannel = {
		signal: channel.signal,
		receive,
		fail(reason) {
			fail(rejected(port, reason));
		},
	};
	const fields = { op: 'subscribeIndex', ...identity };
	const response = exchange(port, 'plugin_request', fields, ack, receiver);
	void response.then(() => {
		if (channel.signal.aborted) {
			// An early cancel may have reached Rust before registration.
			if (!acknowledging && !lifetime.signal.aborted) {
				control('dispose');
			}
			return;
		}
		registered = true;
		// Until the first notice, even an early successful reply needs a deadline.
		if (current) {
			clearTimeout(setupTimer);
		}
		establish();
	}, fail);
	return setup.promise;
}
