import { invoke } from '@tauri-apps/api/core';
import { isNativeServiceError, type ProjectFiles } from '@writers-ide/plugins/native';

type Session = { session: string; round: number };
type Status = { pending: number; cancelled: number; subscriptions: number; peak: number };

export async function waitForStatus(session: string, ready: (state: Status) => boolean) {
	const deadline = performance.now() + 10_000;
	while (performance.now() < deadline) {
		const state = await bounded(invoke<Status>('fixture_status', { session }));
		if (ready(state)) {
			return state;
		}
		await new Promise((resolve) => setTimeout(resolve, 25));
	}
	throw new Error('Native status timeout');
}

// Observe each rejection immediately, even when its outcome is checked after other calls.
export async function readOutcome(files: ProjectFiles, path: string, signal?: AbortSignal) {
	try {
		await files.read(path, { signal });
		return 'success';
	} catch (reason) {
		return isNativeServiceError(reason) ? reason.code : 'unexpected';
	}
}

const status = document.querySelector('p')!;
const steps = document.querySelector('ol')!;

export function step(label: string) {
	status.textContent = label;
	const item = document.createElement('li');
	item.textContent = label;
	steps.append(item);
}

export function check(condition: boolean): asserts condition {
	if (!condition) {
		throw new Error('Fixture check failed');
	}
}

export async function bounded<T>(task: Promise<T>): Promise<T> {
	const timeout = Promise.withResolvers<never>();
	const timer = window.setTimeout(() => timeout.reject(new Error('Fixture timeout')), 10_000);
	try {
		return await Promise.race([task, timeout.promise]);
	} finally {
		window.clearTimeout(timer);
	}
}

export async function run(test: (context: Session) => Promise<'reload' | 'passed'>) {
	let session: string | undefined;
	let passed = false;
	try {
		step('Requesting document session');
		const context = await bounded(invoke<Session>('fixture_session'));
		session = context.session;
		const result = await test(context);
		if (result === 'reload') {
			step(
				context.round === 1
					? 'Round 1 passed. Reloading with an active credential'
					: 'Round 2 passed. Reloading with an active subscription',
			);
			location.reload();
			return;
		}
		passed = true;
		status.dataset.state = 'passed';
		status.textContent = 'All checks passed';
	} catch {
		status.dataset.state = 'failed';
		status.textContent = `Failed: ${status.textContent}`;
	}

	if (session !== undefined) {
		try {
			await bounded(invoke('fixture_report', { session, passed }));
		} catch {
			status.dataset.state = 'failed';
			status.textContent += ' — result delivery not confirmed';
		}
	}
}
