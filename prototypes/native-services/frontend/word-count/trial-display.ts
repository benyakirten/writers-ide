import { check, type Mode } from '../capture/wire';
import { elapsed, passSequence, type Trial } from './trial';

type Frame = { pass: number; maxGapUs: number | null };

export function editorTrial(trial: Trial, applied: () => void) {
	const frames: Frame[] = [];
	const start = Promise.withResolvers<void>();
	const drained = Promise.withResolvers<void>();
	const checkpoints = Array.from({ length: 6 }, () => Promise.withResolvers<void>());
	let started = false;
	let ended = false;
	let appliedCount = 0;
	const sequence = passSequence();
	let pinned: Mode;
	let expected = 0;
	let staleOrder: 'beforeApply' | 'afterApply' | 'none' = 'none';
	let request: number | undefined;
	function stop() {
		if (request !== undefined) {
			cancelAnimationFrame(request);
			request = undefined;
		}
	}
	function pin(mode: Mode, version: number | string) {
		check(!ended && request === undefined && trial !== 'idle');
		const pass = frames.length + 1;
		check(pass <= (trial === 'active' ? 8 : 2));
		if (pass <= 2) {
			check(appliedCount === 0 && mode === (pass === 1 ? 'live' : 'recorded'));
		} else {
			check(started && appliedCount > 0);
		}
		pinned = mode;
		if (mode === 'live') {
			check(typeof version === 'number' && version >= appliedCount && version <= 2);
			expected = 200 + version;
		} else {
			expected = 200 + appliedCount;
		}
		if (pass <= 2) {
			check(expected === 200);
		}
		const row: Frame = { pass, maxGapUs: null };
		frames.push(row);
		let previous: number | undefined;
		function sample(timestamp: number) {
			if (previous !== undefined) {
				row.maxGapUs = Math.max(row.maxGapUs ?? 0, elapsed(previous, timestamp));
			}
			previous = timestamp;
			request = requestAnimationFrame(sample);
		}
		request = requestAnimationFrame(sample);
	}
	function command(name: 'start' | 'drained') {
		check(!ended);
		if (name === 'start') {
			check(!started && frames.length === (trial === 'idle' ? 0 : 2));
			started = true;
			start.resolve();
			return;
		}
		check(started && (trial !== 'active' || sequence.complete()));
		check(request === undefined || trial === 'cancel');
		stop();
		ended = true;
		drained.resolve();
	}
	function receipt(total: number, fresh: boolean) {
		check(!ended && request !== undefined && expected === total);
		stop();
		if (frames.length === 2) {
			check(started && (!fresh || appliedCount === 0));
			if (!fresh) {
				staleOrder = appliedCount ? 'afterApply' : 'beforeApply';
			}
		} else {
			check(fresh);
		}
		return sequence.accept(pinned, total);
	}
	function confirmed(pass: number) {
		checkpoints[pass - 1].resolve();
	}
	async function through(pass: number) {
		if (trial === 'active') {
			await Promise.all(checkpoints.slice(0, pass).map((item) => item.promise));
		}
	}
	return {
		trial,
		pin,
		command,
		receipt,
		confirmed,
		through,
		stop,
		start: start.promise,
		drained: drained.promise,
		applied() {
			appliedCount++;
			applied();
		},
		metrics: () => ({ frames, staleOrder }),
	};
}
