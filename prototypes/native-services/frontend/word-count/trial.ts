import { check, encoder, fields, id, raw, wait, type Mode } from '../capture/wire';

export type Trial = 'idle' | 'active' | 'cancel';
export type Workload = 'small' | 'manuscript';
export const initialTotal = (workload: Workload) => (workload === 'manuscript' ? 200_000 : 200);
export type Role = 'editor' | 'consumer' | 'probe';
export type Reason = 'validation' | 'timeout' | 'transport' | 'cleanup';

// The IPC wait normalizes foreign rejections. Preserve local validation and cleanup
// failures instead when a whole role is racing its deadline or channel retirement.
export async function scenario<T>(deadline: number, run: () => Promise<T>, signal: AbortSignal) {
	let failure: unknown;
	async function execute() {
		try {
			return await run();
		} catch (error) {
			failure = error;
			throw error;
		}
	}
	try {
		return await wait(deadline, execute, signal);
	} catch (error) {
		throw failure ?? signal.reason ?? error;
	}
}

export function sessionTrial(context: unknown, role: Role) {
	const keys = role === 'consumer' ? ['session', 'round', 'offer'] : ['session'];
	const measured = context != null && Object.hasOwn(context, 'measurement');
	const data = fields(context, ...keys, ...(measured ? ['measurement'] : []));
	id(data.session);
	if (role === 'consumer') {
		check(data.round === 1 || data.round === 2);
	}
	if (!measured) {
		return;
	}
	if (data.measurement != null && Object.hasOwn(data.measurement, 'workload')) {
		const { v, trial, workload } = fields(data.measurement, 'v', 'trial', 'workload');
		check(v === 2 && workload === 'manuscript');
		check(trial === 'idle' || trial === 'active' || trial === 'cancel');
		return trial;
	}
	const diagnostic = data.measurement != null && Object.hasOwn(data.measurement, 'diagnostic');
	const {
		v,
		trial,
		diagnostic: enabled,
	} = fields(data.measurement, 'v', 'trial', ...(diagnostic ? ['diagnostic'] : []));
	check(!diagnostic || (trial === 'active' && enabled === true));
	check(v === 1 && (trial === 'idle' || trial === 'active' || trial === 'cancel'));
	return trial;
}

export function notice(value: unknown, role: 'editor' | 'consumer', trial: Trial) {
	if (value == null || !Object.hasOwn(value, 'measure')) {
		return;
	}
	const data =
		role === 'editor' ? fields(value, 'v', 'measure') : fields(value, 'v', 'measure', 'ordinal');
	check(data.v === 1 && encoder.encode(JSON.stringify(data)).length <= 128);
	if (role === 'editor') {
		check(data.measure === 'start' || data.measure === 'drained');
		return data.measure;
	}
	const n = data.ordinal;
	check(trial === 'cancel' && data.measure === 'cancel');
	check(typeof n === 'number' && Number.isInteger(n) && n >= 2 && n <= 100);
	return n;
}

export function elapsed(start: number, end = performance.now()) {
	const us = Math.round((end - start) * 1000);
	check(Number.isInteger(us) && us >= 0 && us <= 75_000_000);
	return us;
}

// Keep redundant refreshes in the native workload evidence and both role reports.
// They never substitute for a required transition or advance a writer checkpoint.
export function passSequence(workload: Workload = 'small') {
	const base = initialTotal(workload);
	const totals = { live: base - 1, recorded: base - 1 };
	let step = 0;
	let extras = 0;
	function accept(mode: Mode, total: number, reads?: number) {
		if (step >= 2 && total === totals[mode]) {
			check(extras < 2 && (reads === undefined || reads === 0));
			extras++;
			return;
		}
		check(step < 6 && total === totals[mode] + 1);
		check(total === base + Math.floor(step / 2));
		check(step === 2 || step === 3 || mode === (step % 2 ? 'recorded' : 'live'));
		check(reads === undefined || reads === (step < 2 ? 100 : 1));
		totals[mode] = total;
		step++;
		return step;
	}
	return { accept, next: (mode: Mode) => totals[mode] + 1, complete: () => step === 6 };
}

export function report(session: string, outcome: object | Reason) {
	id(session);
	return typeof outcome === 'string'
		? raw({ session, passed: false, reason: outcome })
		: raw({ session, passed: true, metrics: outcome });
}
