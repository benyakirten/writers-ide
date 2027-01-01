import { ack } from '../../../../src/lib/plugins/native/replies';
import type { ReadObserver } from '../capture/adapter';
import { check, cleanup, Failure, wait } from '../capture/wire';
import { elapsed } from './trial';

export class Interrupted extends Error {}

export function cancellation() {
	let ordinal = 0;
	let current: AbortController | undefined;
	let at: number | undefined;
	let seen = false;
	let abortUs: number | null = null;
	let rejectUs: number | null = null;
	function cancel(n: number) {
		check(!seen && n <= ordinal);
		seen = true;
		if (n === ordinal && current) {
			at = performance.now();
			current.abort();
		}
	}
	const observer: ReadObserver = {
		async read(until, stop, start, send) {
			const local = new AbortController();
			current = local;
			ordinal++;
			const signal = AbortSignal.any([stop, local.signal]);
			let original: Promise<unknown> | undefined;
			function dispatch() {
				original = start();
				// Attach before abort can win the local race. Never target a later read.
				void original.then(
					() => {
						current = undefined;
					},
					() => {
						current = undefined;
						if (at !== undefined) {
							rejectUs = elapsed(at);
						}
					},
				);
				return original;
			}
			try {
				return await wait(until, dispatch, signal);
			} catch (error) {
				current = undefined;
				if (at === undefined || !original) {
					cleanup(send);
					throw error;
				}
				abortUs = elapsed(at);
				check(error instanceof Failure && error.message === 'cancelled');
				const confirmation = wait(Math.min(until, performance.now() + 2000), send).then(ack);
				const pending = original;
				const [result, confirmed] = await Promise.allSettled([
					wait(until, () => pending),
					confirmation,
				]);
				if (confirmed.status === 'rejected') {
					throw confirmed.reason;
				}
				if (result.status === 'rejected') {
					check(result.reason instanceof Failure && result.reason.message === 'cancelled');
					check(rejectUs !== null);
				}
				// A fulfilled invoke raced the cancellation. The local pass is still interrupted.
				throw new Interrupted();
			}
		},
	};
	return { observer, cancel, timings: () => ({ abortUs, rejectUs }) };
}
