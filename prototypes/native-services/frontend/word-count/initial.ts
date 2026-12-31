import { check, type Mode } from '../capture/wire';

// Count only validated acknowledgements, not rendered values or dispatched invokes.
export function initialCounts() {
	const done = Promise.withResolvers<void>();
	const confirmed = new Set<Mode>();
	function acknowledge(mode: Mode, total: number) {
		check(total === 200 && !confirmed.has(mode));
		confirmed.add(mode);
		if (confirmed.size === 2) {
			done.resolve();
		}
	}
	function wait(signal: AbortSignal) {
		signal.throwIfAborted();
		signal.addEventListener('abort', () => done.reject(signal.reason), { once: true });
		return done.promise;
	}
	return { acknowledge, wait };
}
