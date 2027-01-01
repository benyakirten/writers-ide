import { content, type Invoke } from '../capture/adapter';
import { active, check, fields, id, type Mode } from '../capture/wire';
import { controls, type Control } from './control';
import { createCounter } from './count';
import { Interrupted } from './cancellation';
import { notice } from './trial';
import type { consumerTrial } from './trial-consumer';

function hint(value: unknown) {
	const message = fields(value, 'v', 'deliveryId', 'modes');
	const { modes } = message;
	check(message.v === 1 && Array.isArray(modes));
	check(
		(modes.length === 1 && (modes[0] === 'live' || modes[0] === 'recorded')) ||
			(modes.length === 2 && modes[0] === 'live' && modes[1] === 'recorded'),
	);
	return { deliveryId: id(message.deliveryId), modes: modes as Mode[] };
}

// One instance per confirmed activation. Revocation retires both mode caches.
export function createConsumer(
	session: string,
	credential: string,
	send: Control,
	invoke: Invoke,
	measure: Parameters<typeof content>[2],
	pause?: () => Promise<void>,
	completed?: (mode: Mode, total: number) => void,
	measurement?: ReturnType<typeof consumerTrial>,
) {
	const lane = controls(session, send, credential);
	const progress = measurement?.progress;
	const snapshot = content(credential, invoke, measure, measurement?.observer);
	let count: ReturnType<typeof createCounter> | undefined = createCounter(pause);
	const pending = new Set<Mode>();
	let next: Mode = 'live';
	let lastDelivery: string | undefined;
	let bound = false;
	let started = false;
	let running = false;

	function stop(reason?: unknown) {
		progress?.fail();
		lane.stop(reason);
		pending.clear();
		count = undefined;
	}

	async function pass(mode: Mode) {
		const expires = performance.now() + 60_000;
		const sample = measurement?.begin(mode);
		const timeout = new AbortController();
		const timer = setTimeout(() => timeout.abort(), 60_000);
		const signal = AbortSignal.any([lane.signal, timeout.signal]);
		let passId: string | undefined;
		async function begin(requestId: string, deadline: number) {
			const response = await lane.invoke('begin', { requestId, freshness: mode }, deadline);
			const reply = fields(response, 'v', 'result');
			check(reply.v === 1);
			const data = fields(reply.result, 'passId');
			passId = id(data.passId);
		}
		try {
			const counter = count;
			check(!!counter);
			const handle = await snapshot(mode, signal, begin);
			try {
				if (handle.chapters.length > 101 || (sample && handle.chapters.length !== 100)) {
					throw new Error('Unexpected fixture outline size');
				}
				sample?.outline?.(handle);
			} catch (error) {
				progress?.fail();
				await handle.dispose();
				throw error;
			}
			// The counter owns disposal, including cancellation and chapter failures.
			const total = await counter(sample?.observe(handle) ?? handle, signal);
			active(expires, signal);
			check(!!passId && Number.isSafeInteger(total) && total >= 0);
			sample?.validate(total);
			await lane.confirm('complete', { passId, total }, expires);
			sample?.finish();
			completed?.(mode, total);
		} catch (error) {
			if (sample && passId && error instanceof Interrupted) {
				await lane.confirm('abandon', { passId }, expires);
				sample.finish(true);
				return;
			}
			stop(error);
			if (passId) {
				await lane.confirm('abandon', { passId });
			}
			throw error;
		} finally {
			clearTimeout(timer);
		}
	}

	async function drain() {
		if (running || !bound || lane.signal.aborted) {
			return;
		}
		running = true;
		try {
			while (pending.size) {
				const other = next === 'live' ? 'recorded' : 'live';
				const mode = pending.has(next) ? next : other;
				pending.delete(mode);
				next = mode === 'live' ? 'recorded' : 'live';
				await pass(mode);
			}
			measurement?.drained();
		} catch (error) {
			stop(error);
		} finally {
			running = false;
		}
	}

	async function schedule(value: unknown) {
		active(Infinity, lane.signal);
		if (measurement) {
			const command = notice(value, 'consumer', measurement.trial);
			if (command !== undefined) {
				check(typeof command === 'number');
				measurement.cancel(command);
				return;
			}
		}
		const { modes, deliveryId } = hint(value);
		measurement?.hint(modes);
		check(deliveryId !== lastDelivery);
		lastDelivery = deliveryId;
		for (const mode of modes) {
			pending.add(mode);
		}
		try {
			await lane.confirm('scheduled', { deliveryId });
			void drain();
		} catch (error) {
			stop(error);
			throw error;
		}
	}

	async function bind() {
		check(!started);
		started = true;
		progress?.begin('bind');
		try {
			await lane.confirm('bind', {}, Infinity, schedule);
			bound = true;
			void drain();
		} catch (error) {
			stop(error);
			throw error;
		}
	}
	return { bind, stop, signal: lane.signal };
}
