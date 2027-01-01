import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { Failure } from '../capture/wire';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
const session = 'a'.repeat(32);
const measurement = { v: 1, trial: 'idle' };
const reload = vi.fn();
const status = { dataset: { state: '' }, textContent: '', append: vi.fn() };

beforeEach(() => {
	vi.useFakeTimers();
	vi.stubGlobal('window', globalThis);
	vi.stubGlobal('location', { reload });
	vi.stubGlobal('document', { querySelector: () => status, createElement: () => ({}) });
	const storage = new Map<string, string>();
	vi.stubGlobal('sessionStorage', {
		getItem: (key: string) => storage.get(key) ?? null,
		setItem: (key: string, value: string) => storage.set(key, value),
		removeItem: (key: string) => storage.delete(key),
	});
	invoke.mockReset();
	reload.mockClear();
});

afterEach(() => {
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

it('uses the ordinary report unchanged and only raw for a measured role', async () => {
	const { runRole } = await import('./run');
	invoke.mockResolvedValueOnce({ session }).mockResolvedValueOnce(null);
	await runRole('probe', async () => ({}));
	expect(invoke).toHaveBeenLastCalledWith('fixture_report', { session, passed: true });
	invoke.mockResolvedValueOnce({ session, measurement }).mockResolvedValueOnce(null);
	await runRole('probe', async () => ({}));
	expect(invoke).toHaveBeenLastCalledWith('fixture_report', {
		raw: JSON.stringify({ v: 1, session, passed: true, metrics: {} }),
	});
});

it.each(['idle', 'active'])(
	'checks the second consumer trial (%s) before work or reporting',
	async (trial) => {
		const { runRole } = await import('./run');
		invoke.mockResolvedValueOnce({ session, round: 1, offer: {}, measurement });
		await runRole('consumer', async () => 'reload');
		expect(reload).toHaveBeenCalledOnce();
		expect(invoke).toHaveBeenCalledTimes(1);
		expect(sessionStorage.getItem('word-count-trial')).toBe('idle');
		const second = 'b'.repeat(32);
		invoke
			.mockResolvedValueOnce({ session: second, round: 2, offer: {}, measurement: { v: 1, trial } })
			.mockResolvedValueOnce(null);
		const metrics = { passes: [], abortUs: null, rejectUs: null };
		const execute = vi.fn(async () => metrics);
		await runRole('consumer', execute);
		expect(sessionStorage.getItem('word-count-trial')).toBeNull();
		expect(execute).toHaveBeenCalledTimes(trial === 'idle' ? 1 : 0);
		const outcome =
			trial === 'idle' ? { passed: true, metrics } : { passed: false, reason: 'validation' };
		expect(invoke).toHaveBeenLastCalledWith('fixture_report', {
			raw: JSON.stringify({ v: 1, session: second, ...outcome }),
		});
	},
);

it.each(['start', 'checkpoint', 'drained'] as const)(
	'the existing failure envelope cannot distinguish an editor waiting for %s',
	async (operation) => {
		const { runRole } = await import('./run');
		const { scenario } = await import('./trial');
		const { editorTrial } = await import('./trial-display');
		invoke.mockResolvedValueOnce({ session, measurement: { v: 1, trial: 'active' } });
		invoke.mockResolvedValueOnce(null);
		const editor = editorTrial('active', vi.fn());
		const controller = new AbortController();
		const task = runRole('editor', async () => {
			const wait = operation === 'checkpoint' ? editor.through(4) : editor[operation];
			await scenario(performance.now() + 75000, () => wait, controller.signal);
			return editor.metrics();
		});
		await vi.advanceTimersByTimeAsync(74999);
		expect(invoke).toHaveBeenCalledTimes(1);
		await vi.advanceTimersByTimeAsync(1);
		await task;
		expect(invoke).toHaveBeenCalledTimes(2);
		expect(invoke).toHaveBeenLastCalledWith('fixture_report', {
			raw: JSON.stringify({ v: 1, session, passed: false, reason: 'timeout' }),
		});
	},
);

it('does not send another terminal report when Rust rejects the first one', async () => {
	const { runRole } = await import('./run');
	invoke.mockResolvedValueOnce({ session, measurement });
	invoke.mockRejectedValueOnce({ v: 1, code: 'invalid-input' });
	await runRole('probe', async () => ({}));
	expect(invoke).toHaveBeenCalledTimes(2);
	expect(status.dataset.state).toBe('failed');
	expect(status.textContent).toContain('not confirmed');
});

it('sends one sanitized failure and stops waiting after two seconds without retrying', async () => {
	const { runRole } = await import('./run');
	invoke.mockResolvedValueOnce({ session, measurement }).mockReturnValueOnce(new Promise(() => {}));
	const task = runRole('editor', async () => {
		throw new Failure('cleanup');
	});
	await vi.advanceTimersByTimeAsync(2000);
	await task;
	expect(invoke).toHaveBeenCalledTimes(2);
	expect(invoke).toHaveBeenLastCalledWith('fixture_report', {
		raw: JSON.stringify({ v: 1, session, passed: false, reason: 'cleanup' }),
	});
	expect(status.dataset.state).toBe('failed');
	expect(status.textContent).toContain('not confirmed');
});
