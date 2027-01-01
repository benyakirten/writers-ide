import { invoke } from '@tauri-apps/api/core';
import { run } from '../capture/fixture';
import { check, Failure, wait } from '../capture/wire';
import { bounded } from '../fixture';
import { trackProgress, type Progress } from './progress';
import { report, sessionTrial, type Reason, type Role, type Trial, type Workload } from './trial';

function reason(error: unknown): Reason {
	if (error instanceof Failure) {
		if (error.message === 'deadline-exceeded') {
			return 'timeout';
		}
		return error.message === 'cleanup' ? 'cleanup' : 'transport';
	}
	return 'validation';
}

type Context = { session: string; round?: unknown; offer?: unknown; measurement?: unknown };

export function runRole(
	role: Role,
	test: (
		context: Context,
		trial: Trial | undefined,
		startProgress: () => Progress | undefined,
		workload: Workload,
	) => Promise<object | 'reload'>,
) {
	let progress: Progress | undefined;
	let measured = false;
	let metrics: object = {};
	let first = false;
	async function execute(session: string, value: unknown): Promise<'passed' | 'reload'> {
		const context = value as Context;
		measured = Object.hasOwn(context, 'measurement');
		first = role === 'consumer' && context.round === 1;
		const trial = sessionTrial(context, role);
		// Carry only the fixed label across the one authorized reload, never a credential.
		const key = 'word-count-trial';
		const diagnostic = trial === 'active' && Object.hasOwn(context.measurement!, 'diagnostic');
		const workload =
			trial && Object.hasOwn(context.measurement!, 'workload') ? 'manuscript' : 'small';
		const mode =
			workload === 'manuscript'
				? `manuscript:${trial}`
				: diagnostic
					? 'diagnostic'
					: (trial ?? null);
		if (role === 'consumer' && !first) {
			const previous = sessionStorage.getItem(key);
			sessionStorage.removeItem(key);
			check(previous === mode);
		}
		function startProgress() {
			if (diagnostic && !first) {
				progress ??= trackProgress(session, role, (raw) => invoke('fixture_report', { raw }));
			}
			return progress;
		}
		const result = await test(context, trial, startProgress, workload);
		if (result === 'reload') {
			check(first);
			if (mode) {
				sessionStorage.setItem(key, mode);
			}
			return result;
		}
		check(!first);
		metrics = result;
		return 'passed';
	}
	async function finish(session: string, passed: boolean, error: unknown) {
		if (!measured) {
			return bounded(invoke('fixture_report', { session, passed }));
		}
		check(!first);
		if (passed) {
			progress?.begin('report');
		} else {
			progress?.fail();
		}
		try {
			const raw = report(session, passed ? metrics : reason(error));
			return await wait(performance.now() + 2000, () => invoke('fixture_report', { raw }));
		} finally {
			progress?.stop();
		}
	}
	return run(execute, finish);
}
