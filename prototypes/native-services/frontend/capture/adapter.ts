import { ack } from '../../../../src/lib/plugins/native/replies';
import { blocks, description } from './decode';
import { active, check, cleanup, Failure, raw, wait, type Mode } from './wire';

export interface Invoke {
	(route: 'plugin_request' | 'plugin_control', raw: string): Promise<unknown>;
}

type Measurement = { operation: string; elapsed: number; bytes: number };

export interface ReadObserver {
	read(
		until: number,
		stop: AbortSignal,
		start: () => Promise<unknown>,
		cancel: () => Promise<unknown>,
	): Promise<unknown>;
}

export function content(
	credential: string,
	invoke: Invoke,
	measure: (stats: Measurement) => void,
	observer?: ReadObserver,
) {
	let counter = 0n;
	function next() {
		counter++;
		const requestId = String(counter);
		check(requestId.length <= 128);
		return requestId;
	}
	function request(requestId: string, op: string, args: object) {
		return invoke('plugin_request', raw({ op, credential, requestId, ...args }, 65536));
	}
	function control(requestId: string, op: string, snapshotId?: string) {
		return invoke('plugin_control', raw({ op, credential, requestId, snapshotId }));
	}

	return async function snapshot(
		freshness: Mode,
		signal?: AbortSignal,
		beforeSetup?: (requestId: string, deadline: number) => Promise<void>,
	) {
		const start = performance.now();
		const deadline = start + 10_000;
		active(deadline, signal);
		const setup = next();
		let snapshotId: string | undefined;
		let stopped = false;
		let dispatched = false;
		const release = () => control(setup, 'disposeContent', snapshotId);
		function remember(key: string) {
			snapshotId = key;
			if (stopped) {
				cleanup(release);
			}
		}
		async function receive() {
			if (beforeSetup) {
				await beforeSetup(setup, deadline);
				active(deadline, signal);
			}
			dispatched = true;
			const reply = await request(setup, 'snapshotContent', { freshness });
			const received = performance.now();
			const summary = description(reply, freshness, remember);
			return { summary, received, bytes: (reply as ArrayBuffer).byteLength };
		}
		try {
			const { summary, received, bytes } = await wait(deadline, receive, signal);
			const claim = () => control(setup, 'claimContent', snapshotId);
			ack(await wait(deadline, claim, signal));
			active(deadline, signal);
			measure({ operation: `${freshness} setup`, elapsed: performance.now() - start, bytes });
			// Rust enforces the earlier exact expiry from completion, not claim.
			const expires = (beforeSetup ? start : received) + 60_000;
			const lifetime = new AbortController();
			async function readChapter(chapterId: string, abort?: AbortSignal) {
				const started = performance.now();
				const until = Math.min(expires, started + 30_000);
				const stop = abort ? AbortSignal.any([abort, lifetime.signal]) : lifetime.signal;
				active(until, stop);
				if (!summary.chapters.some((chapter) => chapter.id === chapterId)) {
					throw new Failure('not-found');
				}
				const requestId = next();
				try {
					const read = () => request(requestId, 'readContent', { snapshotId, chapterId });
					const reply =
						observer && freshness === 'recorded'
							? await observer.read(until, stop, read, () => control(requestId, 'cancel'))
							: await wait(until, read, stop);
					const result = blocks(reply);
					active(until, stop);
					measure({
						operation: 'read',
						elapsed: performance.now() - started,
						bytes: (reply as ArrayBuffer).byteLength,
					});
					return result;
				} catch (error) {
					if (!observer || freshness !== 'recorded') {
						cleanup(() => control(requestId, 'cancel'));
					}
					throw error;
				}
			}
			let disposal: Promise<void> | undefined;
			function dispose() {
				lifetime.abort();
				const until = performance.now() + 10_000;
				disposal ??= wait(until, release).then(ack);
				return disposal;
			}
			return Object.freeze({ ...summary, readChapter, dispose });
		} catch (error) {
			stopped = true;
			if (snapshotId) {
				cleanup(release);
			} else if (dispatched) {
				cleanup(() => control(setup, 'cancel'));
			}
			throw error;
		}
	};
}
