import { invoke } from '@tauri-apps/api/core';
import { run } from '../capture/fixture';
import { check, Failure, wait } from '../capture/wire';
import { bounded } from '../fixture';
import { report, sessionTrial, type Reason, type Role, type Trial } from './trial';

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
	test: (context: Context, trial?: Trial) => Promise<object | 'reload'>,
) {
	let measured = false;
	let metrics: object = {};
	let first = false;
	async function execute(_session: string, value: unknown): Promise<'passed' | 'reload'> {
		const context = value as Context;
		measured = Object.hasOwn(context, 'measurement');
		first = role === 'consumer' && context.round === 1;
		const trial = sessionTrial(context, role);
		// Carry only the fixed label across the one authorized reload, never a credential.
		const key = 'word-count-trial';
		if (trial && role === 'consumer' && !first) {
			const previous = sessionStorage.getItem(key);
			sessionStorage.removeItem(key);
			check(previous === trial);
		}
		const result = await test(context, trial);
		if (result === 'reload') {
			check(first);
			if (trial) {
				sessionStorage.setItem(key, trial);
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
		const raw = report(session, passed ? metrics : reason(error));
		return wait(performance.now() + 2000, () => invoke('fixture_report', { raw }));
	}
	return run(execute, finish);
}
