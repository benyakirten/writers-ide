import { check, id, raw } from '../capture/wire';
import type { Role } from './trial';

const phases = {
	editor: ['bind', 'start', 'frame', 'accept', 'apply', 'checkpoint', 'drained', 'close', 'report'],
	consumer: ['bind', 'hint', 'setup', 'read', 'dispose', 'receipt', 'report'],
	probe: ['denials', 'report'],
} as const;

type Phase = (typeof phases)[Role][number];
type Operation = { phase: Phase; pass: number | null; ordinal: number | null };

function bounded(value: number | null, limit: number) {
	return value !== null && Number.isInteger(value) && value >= 1 && value <= limit;
}

export function marker(session: string, role: Role, step: number, operation: Operation) {
	id(session);
	const { phase, pass, ordinal } = operation;
	const allowed: readonly string[] = phases[role];
	check(allowed.includes(phase) && bounded(step, 64));
	const needsPass = ['checkpoint', 'setup', 'read', 'dispose', 'receipt'].includes(phase);
	check(needsPass ? bounded(pass, 8) : pass === null);
	check(phase === 'read' ? bounded(ordinal, 100) : ordinal === null);
	return raw({ session, progress: { step, phase, pass, ordinal } }, 256);
}

export type Progress = ReturnType<typeof trackProgress>;

export function trackProgress(
	session: string,
	role: Role,
	send: (raw: string) => Promise<unknown>,
) {
	let step = 0;
	let pending = false;
	let stopped = false;
	let current: Operation | undefined;
	let timer: ReturnType<typeof setTimeout> | undefined;

	async function publish(operation: Operation) {
		if (pending || step >= 64 || current !== operation) {
			return;
		}
		// Consume the wait even if delivery is uncertain. Never queue behind IPC.
		current = undefined;
		pending = true;
		try {
			const message = marker(session, role, step + 1, operation);
			step++;
			const reply = await send(message);
			check(reply === null);
		} catch {
			// Missing evidence must not change the workload verdict.
			stop();
		} finally {
			pending = false;
		}
	}
	function end() {
		clearTimeout(timer);
		current = undefined;
	}
	function begin(phase: Phase, pass: number | null = null, ordinal: number | null = null) {
		end();
		if (stopped || step >= 64) {
			return;
		}
		const operation = { phase, pass, ordinal };
		current = operation;
		timer = setTimeout(() => void publish(operation), 1000);
	}
	function fail() {
		if (!stopped && current) {
			void publish(current);
		}
		stop();
	}
	function stop() {
		stopped = true;
		end();
	}
	return { begin, end, fail, stop };
}
