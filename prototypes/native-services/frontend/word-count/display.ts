import type { CaptureChange } from '../../../../src/lib/editor/local-project/capture-state';
import { active, chapterLimit, check, fields, id, type Mode } from '../capture/wire';
import { controls, type Control } from './control';
import type { createWriter } from './writer';
import { notice } from './trial';
import type { editorTrial } from './trial-display';

type Pin = { attemptId: string; mode: Mode; version: number | string; expires: number };
export type Totals = Partial<Record<Mode, number>>;
export type Display = ReturnType<typeof createDisplay>;

export function createDisplay(
	session: string,
	opening: ReturnType<typeof createWriter>['opening'],
	send: Control,
	render: (totals: Totals) => void,
	shown?: (mode: Mode, total: number) => void,
	measurement?: ReturnType<typeof editorTrial>,
) {
	const lane = controls(session, send);
	const pending = new Set<Mode>();
	const totals: Totals = {};
	let sending = false;
	let queued = false;
	let recording = false;
	let moving = false;
	let bound = false;
	let disconnect: (() => void) | undefined;
	let current: Pin | undefined;
	let lastDelivery: string | undefined;
	let lastPass: string | undefined;
	let timer: ReturnType<typeof setTimeout> | undefined;

	function discard(attemptId: string) {
		if (current?.attemptId === attemptId) {
			clearTimeout(timer);
			current = undefined;
		}
	}
	function pin(attemptId: string, mode: Mode, version: string | number) {
		check(bound && !lane.signal.aborted);
		measurement?.pin(mode, version);
		clearTimeout(timer);
		current = { attemptId, mode, version, expires: performance.now() + 60_000 };
		timer = setTimeout(() => discard(attemptId), 60_000);
	}
	function stop(reason?: unknown) {
		if (lane.signal.aborted) {
			return;
		}
		lane.stop(reason);
		disconnect?.();
		measurement?.stop();
		clearTimeout(timer);
		current = undefined;
		pending.clear();
		try {
			render({});
		} catch {
			// A broken fixture display must never turn a successful recording into a history fault.
		}
	}
	function show() {
		const visible = moving ? {} : { ...totals };
		if (recording) {
			delete visible.recorded;
		}
		render(visible);
	}
	async function flush() {
		queued = false;
		if (sending || !bound || lane.signal.aborted) {
			return;
		}
		sending = true;
		try {
			while (pending.size) {
				// Outline actions submit in the same turn as acceptance. Send both
				// modes on confirmation, but don't defer newer unsubmitted typing.
				if (pending.has('live') && !pending.has('recorded')) {
					const { sequence, submitted } = opening().state.status();
					if (sequence === submitted) {
						return;
					}
				}
				const modes = (['live', 'recorded'] as const).filter((mode) => pending.has(mode));
				pending.clear();
				await lane.confirm('dirty', { modes });
			}
		} catch (error) {
			stop(error);
		} finally {
			sending = false;
		}
	}
	function invalidate(mode: Mode) {
		delete totals[mode];
		if (!measurement || measurement.trial === 'active') {
			pending.add(mode);
		}
	}
	function changed(change: CaptureChange) {
		if (change === 'closing') {
			stop();
			return;
		}
		if (change === 'recording') {
			recording = true;
		} else if (change === 'moving') {
			moving = true;
		} else if (change === 'unchanged') {
			moving = false;
		} else if (change === 'accepted') {
			invalidate('live');
		} else {
			recording = false;
			invalidate('recorded');
			if (change === 'visited') {
				moving = false;
				invalidate('live');
			}
		}
		try {
			if (change === 'confirmed') {
				measurement?.applied();
			}
			show();
		} catch (error) {
			stop(error);
			return;
		}
		if (pending.size && !sending && !queued) {
			queued = true;
			queueMicrotask(flush);
		}
	}

	async function receive(value: unknown) {
		if (measurement) {
			active(Infinity, lane.signal);
			const command = notice(value, 'editor', measurement.trial);
			if (command !== undefined) {
				check(typeof command === 'string');
				measurement.command(command);
				return;
			}
		}
		const message = fields(value, 'v', 'deliveryId', 'passId', 'attemptId', 'freshness', 'total');
		const deliveryId = id(message.deliveryId);
		const passId = id(message.passId);
		const attemptId = id(message.attemptId);
		const { total } = message;
		check(
			message.v === 1 &&
				typeof total === 'number' &&
				Number.isSafeInteger(total) &&
				total >= 0 &&
				total <= 101 * chapterLimit,
		);
		check(deliveryId !== lastDelivery && passId !== lastPass);
		check(current?.attemptId === attemptId && message.freshness === current.mode);
		const { mode, version, expires } = current;
		active(expires, lane.signal);
		const { state, positionId } = opening();
		const fresh =
			!moving &&
			(mode === 'live'
				? state.status().sequence === version
				: !recording && positionId === version);
		const pass = measurement?.receipt(total, fresh);
		discard(attemptId);
		lastDelivery = deliveryId;
		lastPass = passId;
		try {
			if (fresh) {
				totals[mode] = total;
				show();
			}
			// The native lane merges a stale receipt into its pending refresh set.
			const outcome = fresh ? 'shown' : 'stale';
			await lane.confirm('received', { deliveryId, passId, outcome }, expires);
			if (pass !== undefined) {
				measurement?.confirmed(pass);
			}
			if (fresh) {
				shown?.(mode, total);
			}
		} catch (error) {
			stop(error);
			throw error;
		}
	}

	async function bind() {
		check(!disconnect && !lane.signal.aborted);
		const { state, signal } = opening();
		disconnect = state.observe(changed);
		signal.addEventListener('abort', () => stop(), { once: true, signal: lane.signal });
		try {
			await lane.confirm('bind', {}, Infinity, receive);
			bound = true;
			void flush();
		} catch (error) {
			stop(error);
			throw error;
		}
	}
	return { bind, pin, discard, stop, signal: lane.signal };
}
