import { Channel, invoke } from '@tauri-apps/api/core';
import { bounded, step } from '../fixture';
import { check, Failure, raw } from './wire';

export async function denied(command: string, message: object, channel?: Channel<unknown>) {
	step(`Checking access denial for ${command}`);
	const args = { raw: raw(message), channel };
	try {
		await bounded(invoke(command, args));
	} catch (reason) {
		check(typeof reason === 'string');
		check(
			reason === `Command ${command} not allowed by ACL` ||
				reason.startsWith(`${command} not allowed on window `) ||
				reason.startsWith(`${command} explicitly denied on origin `),
		);
		return;
	}
	throw new Error('Unexpected command access');
}

export function denyEditor(session: string) {
	return denied('editor_capture', { op: 'enroll', session }, new Channel<unknown>());
}

export async function denyPlugin() {
	const identity = { credential: 'dummy', requestId: '1' };
	await denied('plugin_activation', { op: 'attach', attemptId: 'dummy', ticket: 'dummy' });
	await denied('plugin_request', { op: 'snapshotContent', freshness: 'live', ...identity });
	await denied('plugin_control', { op: 'cancel', ...identity });
}

export function diagnostic(error: unknown) {
	return error instanceof Failure ? error.message : 'invalid exchange';
}

export async function run(
	test: (session: string, context: unknown) => Promise<'reload' | 'passed'>,
	report?: (session: string, passed: boolean, error: unknown) => Promise<unknown>,
) {
	const status = document.querySelector('p')!;
	let session: string | undefined;
	let passed = false;
	let failure: unknown;
	try {
		step('Requesting document session');
		const context = await bounded(invoke<{ session: unknown }>('fixture_session'));
		check(typeof context.session === 'string' && context.session.length > 0);
		session = context.session;
		const result = await test(session, context);
		if (result === 'reload') {
			step('File-only access refused. Reloading for content access');
			location.reload();
			return;
		}
		passed = true;
		status.dataset.state = 'passed';
		status.textContent = 'All checks passed';
	} catch (error) {
		failure = error;
		status.dataset.state = 'failed';
		status.textContent = `Failed: ${status.textContent} (${diagnostic(error)})`;
	}
	if (session !== undefined) {
		try {
			const result = report
				? await report(session, passed, failure)
				: await bounded(invoke('fixture_report', { session, passed }));
			check(result === null);
		} catch {
			status.dataset.state = 'failed';
			status.textContent += ' — result delivery not confirmed';
		}
	}
}
