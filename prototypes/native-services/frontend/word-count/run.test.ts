import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { Failure } from '../capture/wire';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
const session = 'a'.repeat(32);
const measurement = { v: 1, trial: 'idle' };
const active = { v: 1, trial: 'active' };
const manuscript = { v: 2, trial: 'active', workload: 'manuscript' };
const diagnostic = { ...active, diagnostic: true };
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

it('keeps the manuscript workload across reload and uses the v1 terminal envelope', async () => {
	const { runRole } = await import('./run');
	const context = { session, offer: {}, measurement: manuscript };
	invoke.mockResolvedValueOnce({ ...context, round: 1 });
	await runRole('consumer', async () => 'reload');
	invoke.mockResolvedValueOnce({ ...context, round: 2 }).mockResolvedValueOnce(null);
	await runRole('consumer', async (_, trial, start, workload) => {
		expect(trial).toBe('active');
		expect(workload).toBe('manuscript');
		expect(start()).toBeUndefined();
		return {};
	});
	expect(invoke).toHaveBeenLastCalledWith('fixture_report', {
		raw: JSON.stringify({ v: 1, session, passed: true, metrics: {} }),
	});
});

it.each([
	[{ measurement: active }, { measurement: manuscript }],
	[{ measurement: manuscript }, { measurement: active }],
	[{ measurement: manuscript }, { measurement: { ...manuscript, trial: 'idle' } }],
	[{ measurement: diagnostic }, { measurement: active }],
	[{ measurement: active }, { measurement: diagnostic }],
	[{ measurement: diagnostic }, {}],
	[{}, { measurement: diagnostic }],
])('rejects consumer mode changes across reload: %j to %j', async (first, second) => {
	const { runRole } = await import('./run');
	invoke.mockResolvedValueOnce({ session, round: 1, offer: {}, ...first });
	await runRole('consumer', async () => 'reload');
	invoke
		.mockResolvedValueOnce({ session, round: 2, offer: {}, ...second })
		.mockResolvedValueOnce(null);
	const execute = vi.fn(async () => ({}));
	await runRole('consumer', execute);
	expect(execute).not.toHaveBeenCalled();
	expect(sessionStorage.getItem('word-count-trial')).toBeNull();
	expect(status.dataset.state).toBe('failed');
});

it('keeps diagnostics silent until the second consumer starts after confirmation', async () => {
	const { runRole } = await import('./run');
	const context = { offer: {}, measurement: diagnostic };
	invoke.mockResolvedValueOnce({ session, round: 1, ...context });
	await runRole('consumer', async (_context, _trial, start) => {
		expect(start()).toBeUndefined();
		return 'reload';
	});
	const confirmed = Promise.withResolvers<void>();
	const second = 'b'.repeat(32);
	invoke.mockResolvedValueOnce({ session: second, round: 2, ...context }).mockResolvedValue(null);
	const task = runRole('consumer', async (_context, trial, start) => {
		expect(trial).toBe('active');
		await confirmed.promise;
		start()?.begin('bind');
		throw new Error('failed');
	});
	await vi.advanceTimersByTimeAsync(1500);
	expect(invoke).toHaveBeenCalledTimes(2);
	confirmed.resolve();
	await task;
	expect(invoke).toHaveBeenNthCalledWith(3, 'fixture_report', {
		raw: JSON.stringify({
			v: 1,
			session: second,
			progress: { step: 1, phase: 'bind', pass: null, ordinal: null },
		}),
	});
	expect(invoke).toHaveBeenCalledTimes(4);
});

it('does not wait for a pending marker before sending the terminal report', async () => {
	const { runRole } = await import('./run');
	const done = Promise.withResolvers<object>();
	invoke
		.mockResolvedValueOnce({ session, measurement: diagnostic })
		.mockReturnValueOnce(new Promise(() => {}))
		.mockResolvedValueOnce(null);
	const task = runRole('probe', async (_context, _trial, start) => {
		start()?.begin('denials');
		return done.promise;
	});
	await vi.advanceTimersByTimeAsync(1000);
	expect(invoke).toHaveBeenNthCalledWith(2, 'fixture_report', {
		raw: JSON.stringify({
			v: 1,
			session,
			progress: { step: 1, phase: 'denials', pass: null, ordinal: null },
		}),
	});
	done.resolve({});
	await task;
	await vi.advanceTimersByTimeAsync(3000);
	expect(invoke).toHaveBeenCalledTimes(3);
	expect(invoke).toHaveBeenLastCalledWith('fixture_report', {
		raw: JSON.stringify({ v: 1, session, passed: true, metrics: {} }),
	});
});

it('marks a stalled terminal call without changing its two-second deadline or retrying', async () => {
	const { runRole } = await import('./run');
	invoke
		.mockResolvedValueOnce({ session, measurement: diagnostic })
		.mockReturnValueOnce(new Promise(() => {}))
		.mockResolvedValueOnce(null);
	const task = runRole('probe', async (_context, _trial, start) => {
		start()?.begin('denials');
		return {};
	});
	await vi.advanceTimersByTimeAsync(2000);
	await task;
	expect(invoke).toHaveBeenCalledTimes(3);
	expect(invoke).toHaveBeenLastCalledWith('fixture_report', {
		raw: JSON.stringify({
			v: 1,
			session,
			progress: { step: 1, phase: 'report', pass: null, ordinal: null },
		}),
	});
	expect(status.dataset.state).toBe('failed');
});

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
		const task = runRole('editor', async (_context, _trial, start) => {
			expect(start()).toBeUndefined();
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

it.each(['start', 'checkpoint', 'drained'] as const)(
	'marks a diagnostic editor %s wait once without renewing the scenario deadline',
	async (phase) => {
		const { runRole } = await import('./run');
		const { scenario } = await import('./trial');
		const { editorTrial } = await import('./trial-display');
		invoke.mockResolvedValueOnce({ session, measurement: diagnostic }).mockResolvedValue(null);
		const editor = editorTrial('active', vi.fn());
		const controller = new AbortController();
		const pass = phase === 'checkpoint' ? 4 : null;
		const task = runRole('editor', async (_context, _trial, start) => {
			start()?.begin(phase, pass);
			const wait = phase === 'checkpoint' ? editor.through(4) : editor[phase];
			await scenario(performance.now() + 75000, () => wait, controller.signal);
			return editor.metrics();
		});
		await vi.advanceTimersByTimeAsync(999);
		expect(invoke).toHaveBeenCalledTimes(1);
		await vi.advanceTimersByTimeAsync(1);
		expect(invoke).toHaveBeenLastCalledWith('fixture_report', {
			raw: JSON.stringify({ v: 1, session, progress: { step: 1, phase, pass, ordinal: null } }),
		});
		await vi.advanceTimersByTimeAsync(74000);
		await task;
		expect(invoke).toHaveBeenCalledTimes(3);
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
