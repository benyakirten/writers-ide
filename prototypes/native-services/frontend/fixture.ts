import { invoke } from '@tauri-apps/api/core';

type Session = { session: string; round: number };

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
	const timer = window.setTimeout(() => timeout.reject(new Error('Fixture timeout')), 5000);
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
			step('Round 1 passed. Reloading with an active credential');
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
