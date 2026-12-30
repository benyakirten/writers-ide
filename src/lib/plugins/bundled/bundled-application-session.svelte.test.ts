import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import * as wordProcessing from '../../../../packages-js/word-processing/src/service.svelte';
import { BarItemRegistry } from '../../editor/state/docking/bar-item-registry.svelte';
import { TabStateRegistry } from '../../editor/state/tabs/tab-state-registry.svelte';
import { workQueue } from '../../editor/state/work-queue.svelte';
import { createApplicationComponentHost } from '../host/application-component-host.svelte';
import {
	BundledApplicationSession,
	createBundledSessionOwner,
} from './bundled-application-session';
import type { BundledManagementSnapshot } from './bundled-management';
import { EnablementCoreCoordinator } from '../enablement/core/enablement-core';
import {
	BUNDLED_WORD_PROCESSING_IDENTITY as provider,
	BUNDLED_BASIC_MENU_IDENTITY as consumer,
	BUNDLED_BASIC_MENU_PLACEMENT_ID as placement,
	BUNDLED_PROJECT_OUTLINE_IDENTITY as outline,
	BUNDLED_PROJECT_OUTLINE_PLACEMENT_ID as outlinePlacement,
} from './bundled-identities';

type Assembly = ReturnType<typeof createApplicationComponentHost>;
type SessionOptions = NonNullable<ConstructorParameters<typeof BundledApplicationSession>[0]>;
type AssemblyOptions = Parameters<NonNullable<SessionOptions['createAssembly']>>[0];
type FixtureOptions = { failRegistration?: boolean; failDispose?: boolean };
const cleanups: (() => Promise<void>)[] = [];
const cleanupGates: (() => void)[] = [];

function deferredPhysicalCleanup() {
	let resolve!: () => void;
	let reject!: (error: Error) => void;
	const promise = new Promise<void>((finish, fail) => {
		resolve = finish;
		reject = fail;
	});
	// Keep intentional failures observed even on a runtime that discards the private handle.
	void promise.catch(() => {});
	cleanupGates.push(resolve);
	return { promise, resolve, reject };
}

function controlPhysicalCleanup() {
	const create = wordProcessing.createFencedWordProcessingService;
	const handles: {
		gate: ReturnType<typeof deferredPhysicalCleanup>;
		dispose: ReturnType<typeof vi.spyOn>;
		disposeService: () => void;
		whenCleanupSettled: ReturnType<typeof vi.fn<() => Promise<void>>>;
	}[] = [];
	vi.spyOn(wordProcessing, 'createFencedWordProcessingService').mockImplementation(
		(sources, fence) => {
			const handle = create(sources, fence);
			const gate = deferredPhysicalCleanup();
			const disposeService = handle.service.dispose.bind(handle.service);
			const dispose = vi.spyOn(handle.service, 'dispose');
			const whenCleanupSettled = vi.fn(() => gate.promise);
			handles.push({ gate, dispose, disposeService, whenCleanupSettled });
			return { ...handle, whenCleanupSettled };
		},
	);
	return handles;
}

function observeSettlement(promise: Promise<unknown>) {
	const settled = vi.fn();
	void promise.then(settled, settled);
	return settled;
}

async function settle(): Promise<void> {
	for (let index = 0; index < 12; index++) {
		await Promise.resolve();
	}
	flushSync();
}

function fixture(options: FixtureOptions = {}) {
	const bars = new BarItemRegistry();
	const views = new TabStateRegistry();
	let assembly!: Assembly;
	let disposeAssembly!: () => void;
	const dispose = vi.fn(() => {
		if (options.failDispose) {
			throw new Error('Injected assembly cleanup failure');
		}
		disposeAssembly();
	});
	const createAssembly = vi.fn((hostOptions: AssemblyOptions) => {
		assembly = createApplicationComponentHost({ ...hostOptions, bars, views, workQueue });
		disposeAssembly = assembly.dispose;
		if (options.failRegistration) {
			vi.spyOn(assembly.host, 'register').mockImplementation(() => {
				throw new Error('Injected structural registration failure');
			});
		}
		return { ...assembly, dispose };
	});
	const session = new BundledApplicationSession({ createAssembly });
	cleanups.push(async () => {
		await session.shutdown().catch(() => {});
		// A failed shutdown deliberately retains ownership. Release test-local resources only.
		disposeAssembly();
	});
	return {
		session,
		management: session.management,
		bars,
		views,
		assembly,
		createAssembly,
		dispose,
	};
}

function choice(snapshot: BundledManagementSnapshot, packageId: string) {
	return snapshot.planning.applications.find((row) => row.packageId === packageId)?.choice;
}

afterEach(async () => {
	for (const resolve of cleanupGates.splice(0)) {
		resolve();
	}
	for (const cleanup of cleanups.splice(0).reverse()) {
		await cleanup();
	}
	vi.restoreAllMocks();
	flushSync();
});

describe('bundled application session', () => {
	it('starts the four bundled components with one assembly and no feature-owned editor view', async () => {
		const f = fixture();
		await settle();
		const snapshot = f.management.snapshot();
		expect(f.createAssembly).toHaveBeenCalledOnce();
		expect(f.assembly.host.list().map((row) => row.status)).toEqual([
			'active',
			'active',
			'active',
			'active',
		]);
		expect(snapshot).toMatchObject({
			unavailable: false,
			closed: false,
			pending: false,
			adapterErrors: [],
		});
		expect(snapshot.planning.windows).toEqual([
			{ id: 'workspace', name: 'Workspace', openings: [] },
		]);
		expect(snapshot.planning.instances).toHaveLength(4);
		expect(snapshot.planning.instances.every((row) => row.status === 'active')).toBe(true);
		expect(choice(snapshot, provider.packageId)).toBe('enabled');
		expect(choice(snapshot, consumer.packageId)).toBe('enabled');
		expect(choice(snapshot, outline.packageId)).toBe('enabled');
		expect(f.session.outlineSlot.panel?.component).toBeTypeOf('function');
		expect(Object.keys(f.bars.items).sort()).toEqual([placement, outlinePlacement].sort());
		expect(f.bars.size(placement, false)).toBe(2);
		expect(f.bars.size(placement, true)).toBe(1);
		expect(Object.keys(f.views.items)).toEqual([]);
		expect(Object.isFrozen(snapshot)).toBe(true);
		expect(Object.isFrozen(snapshot.adapterErrors)).toBe(true);
	});

	it('owns the outline presentation only for its own activation', async () => {
		const f = fixture();
		await settle();
		const firstPanel = f.session.outlineSlot.panel;
		expect(firstPanel).toBeDefined();
		const disable = f.management.review({
			kind: 'application-choice',
			component: outline,
			choice: 'disabled',
		});
		expect(disable.requiresConsent).toBe(false);
		expect(disable.stops.map(({ componentId }) => componentId)).toEqual([outline.componentId]);
		await f.management.confirm(disable, { consent: true });
		expect(f.session.outlineSlot.panel).toBeUndefined();
		expect(f.bars.items[outlinePlacement]).toBeUndefined();
		expect(f.bars.size(outlinePlacement, true)).toBe(3);
		expect(f.bars.items[placement]).toBeDefined();
		const enable = f.management.review({
			kind: 'application-choice',
			component: outline,
			choice: 'enabled',
		});
		await f.management.confirm(enable, { consent: true });
		expect(f.bars.items[outlinePlacement]).toBeDefined();
		const nextPanel = f.session.outlineSlot.panel;
		expect(nextPanel?.component).toBe(firstPanel?.component);
		expect(nextPanel).not.toBe(firstPanel);
		await f.session.shutdown();
		expect(f.session.outlineSlot.panel).toBeUndefined();
	});

	it('exposes only a frozen reviewed-management facade, not host or source controls', async () => {
		const f = fixture();
		await settle();
		expect(Object.keys(f.management).sort()).toEqual([
			'cancelReview',
			'confirm',
			'review',
			'snapshot',
			'subscribe',
		]);
		expect(Object.isFrozen(f.management)).toBe(true);
		for (const name of [
			'host',
			'source',
			'coordinator',
			'register',
			'activate',
			'deactivate',
			'admit',
			'setPolicy',
			'shutdown',
			'prepareClose',
			'resume',
		]) {
			expect(f.management).not.toHaveProperty(name);
		}
	});

	it('prepares the real bundled host without disposing features or releasing session ownership', async () => {
		const f = fixture();
		const create = vi.fn(() => f.session);
		const acquire = createBundledSessionOwner(create);
		const lease = await acquire();
		await settle();
		const before = f.management.snapshot();
		const presentations = f.bars.items[placement];
		const review = f.management.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'disabled',
		});
		const preparation = f.session.prepareClose();
		expect(Object.isFrozen(preparation)).toBe(true);
		expect(f.session.prepareClose()).toBe(preparation);
		expect(() => f.management.review({ kind: 'recheck' })).toThrow();
		expect(() => f.management.confirm(review, { consent: true })).toThrow();
		await preparation.settled;
		await settle();
		expect(f.session.prepareClose()).toBe(preparation);
		expect(f.management.snapshot()).toMatchObject({
			closed: false,
			unavailable: false,
			pending: false,
		});
		expect(f.management.snapshot().planning.instances).toEqual(before.planning.instances);
		expect(f.management.snapshot().planning.applications).toEqual(before.planning.applications);
		expect(f.assembly.host.list().every((row) => row.status === 'active')).toBe(true);
		expect(f.bars.items[placement]).toBe(presentations);
		expect(f.dispose).not.toHaveBeenCalled();
		await expect(acquire()).rejects.toThrow('already owns');
		preparation.resume();
		expect(() => f.management.confirm(review, { consent: true })).toThrow();
		const fresh = f.management.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'disabled',
		});
		expect((await f.management.confirm(fresh, { consent: true })).write).toBe('saved-to-memory');
		expect(choice(f.management.snapshot(), consumer.packageId)).toBe('disabled');
		expect(f.bars.items[placement]).toBeUndefined();
		expect(f.createAssembly).toHaveBeenCalledOnce();
		expect(create).toHaveBeenCalledOnce();
		expect(f.dispose).not.toHaveBeenCalled();
		await lease.release();
		expect(f.dispose).toHaveBeenCalledOnce();
	});

	it('holds actual bundled startup until preparation resumes without replacing the assembly', async () => {
		const f = fixture();
		const preparation = f.session.prepareClose();
		await preparation.settled;
		await settle();
		expect(f.assembly.host.list().every((row) => row.status !== 'active')).toBe(true);
		expect(Object.keys(f.bars.items)).toEqual([]);
		expect(f.dispose).not.toHaveBeenCalled();
		preparation.resume();
		await settle();
		expect(f.assembly.host.list().every((row) => row.status === 'active')).toBe(true);
		expect(Object.keys(f.bars.items).sort()).toEqual([placement, outlinePlacement].sort());
		expect(f.createAssembly).toHaveBeenCalledOnce();
		expect(f.management.snapshot().unavailable).toBe(false);
	});

	it('keeps stale session preparations from releasing a later close attempt', async () => {
		const f = fixture();
		await settle();
		const first = f.session.prepareClose();
		await first.settled;
		first.resume();
		const second = f.session.prepareClose();
		expect(second).not.toBe(first);
		expect(() => first.resume()).toThrow(/stale/i);
		expect(f.session.prepareClose()).toBe(second);
		expect(() => f.management.review({ kind: 'recheck' })).toThrow();
		await second.settled;
		second.resume();
		expect(() => second.resume()).toThrow(/stale/i);
		const fresh = f.management.review({ kind: 'recheck' });
		await f.management.confirm(fresh, { consent: true });
		expect(f.dispose).not.toHaveBeenCalled();
	});

	it('cannot resume a session once shutdown starts, even before preparation settles', async () => {
		const f = fixture();
		await settle();
		const preparation = f.session.prepareClose();
		const rejected = expect(preparation.settled).rejects.toThrow();
		const shutdown = f.session.shutdown();
		expect(() => preparation.resume()).toThrow();
		await rejected;
		await shutdown;
		expect(() => preparation.resume()).toThrow();
		await expect(Promise.resolve().then(() => f.session.prepareClose().settled)).rejects.toThrow();
		expect(f.dispose).toHaveBeenCalledOnce();
		expect(f.management.snapshot().closed).toBe(true);
	});

	it('retains failed session teardown and never treats resume as cleanup recovery', async () => {
		const f = fixture({ failDispose: true });
		await settle();
		const preparation = f.session.prepareClose();
		await preparation.settled;
		const shutdown = f.session.shutdown();
		await expect(shutdown).rejects.toThrow('Injected assembly cleanup failure');
		expect(() => preparation.resume()).toThrow();
		expect(f.session.shutdown()).toBe(shutdown);
		expect(f.management.snapshot()).toMatchObject({ closed: true, unavailable: true });
		expect(f.management.snapshot().planning.windows).toHaveLength(1);
		expect(f.dispose).toHaveBeenCalledOnce();
	});

	it('refuses preparation after failed structural initialization without claiming successful disposal', async () => {
		const f = fixture({ failRegistration: true });
		await settle();
		expect(f.management.snapshot().unavailable).toBe(true);
		await expect(Promise.resolve().then(() => f.session.prepareClose().settled)).rejects.toThrow();
		expect(f.management.snapshot().unavailable).toBe(true);
		expect(f.createAssembly).toHaveBeenCalledOnce();
		await f.session.shutdown();
		expect(f.dispose).toHaveBeenCalledOnce();
	});

	it('reviews cascade stops without mutation, preserves menu intent and restores both features', async () => {
		const f = fixture();
		await settle();
		const initial = f.management.snapshot();
		const disable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		expect(disable.requiresConsent).toBe(true);
		expect(disable.changes).toHaveLength(1);
		expect(disable.changes[0]).toMatchObject({
			component: provider,
			before: 'enabled',
			after: 'disabled',
		});
		expect(disable.stops.map((row) => row.componentId)).toEqual(['toolbar', 'editor']);
		expect(f.management.snapshot().planning.source).toEqual(initial.planning.source);
		expect(f.assembly.host.list().every((row) => row.status === 'active')).toBe(true);
		const result = await f.management.confirm(disable, { consent: true });
		expect(result.write).toBe('saved-to-memory');
		const outcomes = Object.fromEntries(
			result.instances.map(({ componentId, outcome }) => [componentId, outcome]),
		);
		expect(outcomes).toEqual({
			toolbar: 'stopped',
			editor: 'stopped',
			outline: 'unchanged',
			elements: 'unchanged',
		});
		const disabled = f.management.snapshot();
		expect(choice(disabled, provider.packageId)).toBe('disabled');
		expect(choice(disabled, consumer.packageId)).toBe('enabled');
		expect(f.bars.items[placement]).toBeUndefined();
		const enable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'enabled',
		});
		expect(enable.starts.map((row) => row.componentId)).toEqual(['editor', 'toolbar']);
		await f.management.confirm(enable, { consent: true });
		expect(f.assembly.host.list().every((row) => row.status === 'active')).toBe(true);
		expect(Object.keys(f.bars.items).sort()).toEqual([placement, outlinePlacement].sort());
		expect(f.management.snapshot().planning.source.revision).toBeGreaterThan(
			initial.planning.source.revision,
		);
		expect(f.createAssembly).toHaveBeenCalledOnce();
	});

	it('allows one manager subscriber, releases it and reopens without replacing the session', async () => {
		const f = fixture();
		await settle();
		const first = vi.fn();
		const release = f.management.subscribe(first);
		expect(first).toHaveBeenCalledOnce();
		expect(() => f.management.subscribe(() => {})).toThrow();
		const review = f.management.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'disabled',
		});
		const admitted = f.management.confirm(review, { consent: true });
		release();
		f.management.cancelReview();
		await admitted;
		await settle();
		expect(first).toHaveBeenCalledOnce();
		const reopened = vi.fn();
		const releaseReopened = f.management.subscribe(reopened);
		expect(reopened).toHaveBeenCalledOnce();
		expect(reopened.mock.calls[0][0].result.write).toBe('saved-to-memory');
		expect(choice(reopened.mock.calls[0][0], consumer.packageId)).toBe('disabled');
		expect(f.createAssembly).toHaveBeenCalledOnce();
		release();
		expect(() => f.management.subscribe(() => {})).toThrow();
		releaseReopened();
		const finalRelease = f.management.subscribe(() => {});
		finalRelease();
	});

	it('cancels an unconfirmed review and invalidates outstanding reviews as shutdown starts', async () => {
		const f = fixture();
		await settle();
		const canceled = f.management.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'disabled',
		});
		f.management.cancelReview();
		expect(() => f.management.confirm(canceled, { consent: true })).toThrow();
		const outstanding = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		const shutdown = f.session.shutdown();
		expect(() => f.management.confirm(outstanding, { consent: true })).toThrow();
		expect(() => f.management.review({ kind: 'recheck' })).toThrow();
		await shutdown;
	});

	it('shuts down idempotently and disposes the owned assembly only once', async () => {
		const f = fixture();
		await settle();
		const first = f.session.shutdown();
		const second = f.session.shutdown();
		expect(second).toBe(first);
		await first;
		expect(f.session.shutdown()).toBe(first);
		expect(f.dispose).toHaveBeenCalledOnce();
		expect(f.management.snapshot().closed).toBe(true);
		expect(Object.keys(f.bars.items)).toEqual([]);
		expect(Object.keys(f.views.items)).toEqual([]);
		expect(() => f.management.subscribe(() => {})).toThrow();
	});

	it('surfaces failed structural initialization as unavailable and retains ownership for cleanup', async () => {
		const f = fixture({ failRegistration: true });
		await settle();
		const snapshot = f.management.snapshot();
		expect(snapshot.unavailable).toBe(true);
		expect(snapshot.adapterErrors).toContainEqual({
			placementId: 'workspace',
			message: 'Injected structural registration failure',
		});
		expect(Object.keys(f.bars.items)).toEqual([]);
		await f.session.shutdown();
		expect(f.dispose).toHaveBeenCalledOnce();
	});

	it('refuses new reviews after structural initialization has made the session unavailable', async () => {
		const f = fixture({ failRegistration: true });
		await settle();
		expect(f.management.snapshot().unavailable).toBe(true);
		expect(() => f.management.review({ kind: 'recheck' })).toThrow();
	});

	it('surfaces an assembly factory failure instead of throwing out of construction', async () => {
		const session = new BundledApplicationSession({
			createAssembly() {
				throw new Error('Injected assembly construction failure');
			},
		});
		cleanups.push(() => session.shutdown());
		expect(session.management.snapshot()).toMatchObject({
			unavailable: true,
			adapterErrors: [
				{ placementId: 'workspace', message: 'Injected assembly construction failure' },
			],
		});
		await expect(Promise.resolve().then(() => session.prepareClose().settled)).rejects.toThrow();
		await session.shutdown();
	});
});

describe('private deferred physical cleanup ownership', () => {
	it('keeps a retained close preparation fenced after prior physical cleanup rejects', async () => {
		const handles = controlPhysicalCleanup();
		const prepareClose = vi.spyOn(EnablementCoreCoordinator.prototype, 'prepareClose');
		const f = fixture();
		await settle();
		const disable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		await f.management.confirm(disable, { consent: true });
		expect(handles[0].dispose).toHaveBeenCalledOnce();
		const preparation = f.session.prepareClose();
		expect(Object.isFrozen(preparation)).toBe(true);
		expect(f.session.prepareClose()).toBe(preparation);
		const corePreparation = prepareClose.mock.results[0].value;
		const coordinator = prepareClose.mock.contexts[0] as InstanceType<
			typeof EnablementCoreCoordinator
		>;
		expect(preparation.settled).toBe(corePreparation.settled);
		await preparation.settled;
		await settle();
		const before = f.management.snapshot();
		const hostBefore = f.assembly.host.list();
		expect(before).toMatchObject({ closed: false, pending: false, unavailable: false });
		expect(hostBefore.filter(({ status }) => status === 'active')).toHaveLength(2);
		expect(f.session.outlineSlot.panel).toBeDefined();
		const failure = new Error('Retired cleanup failed during close preparation');
		handles[0].gate.reject(failure);
		await settle();
		expect(() => preparation.resume()).toThrow('Plugin session unavailable');
		// Preparation is not a snapshot field. Core handle identity proves it was not released.
		expect(coordinator.prepareClose()).toBe(corePreparation);
		await settle();
		expect(f.management.snapshot()).toMatchObject({
			closed: false,
			pending: false,
			unavailable: true,
			planning: before.planning,
			adapterErrors: [{ placementId: 'workspace', message: failure.message }],
		});
		expect(f.assembly.host.list()).toEqual(hostBefore);
		expect(handles).toHaveLength(1);
		expect(Object.keys(f.bars.items)).toEqual([outlinePlacement]);
		expect(f.dispose).not.toHaveBeenCalled();
		const shutdown = f.session.shutdown();
		await expect(shutdown).rejects.toBe(failure);
		expect(f.session.shutdown()).toBe(shutdown);
		expect(() => preparation.resume()).toThrow('Plugin session unavailable');
		expect(f.management.snapshot()).toMatchObject({ closed: true, unavailable: true });
		expect(f.assembly.host.list().every((row) => row.status !== 'active')).toBe(true);
		expect(handles).toHaveLength(1);
		expect(f.dispose).toHaveBeenCalledOnce();
	});

	it('notifies management of a previous activation cleanup failure without a snapshot read or action', async () => {
		const handles = controlPhysicalCleanup();
		const f = fixture();
		await settle();
		const listener = vi.fn<(snapshot: BundledManagementSnapshot) => void>();
		const release = f.management.subscribe(listener);
		expect(listener).toHaveBeenCalledOnce();
		expect(listener.mock.calls[0][0]).toMatchObject({ unavailable: false, adapterErrors: [] });
		expect(() => f.management.subscribe(() => {})).toThrow();
		const disable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		await f.management.confirm(disable, { consent: true });
		const enable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'enabled',
		});
		await f.management.confirm(enable, { consent: true });
		await settle();
		listener.mockClear();
		const failure = new Error('Retired activation cleanup notification');
		handles[0].gate.reject(failure);
		await settle();
		expect(listener).toHaveBeenCalledOnce();
		expect(listener.mock.calls[0][0]).toMatchObject({
			closed: false,
			unavailable: true,
			adapterErrors: [{ placementId: 'workspace', message: failure.message }],
		});
		release();
		handles[1].gate.resolve();
		await expect(f.session.shutdown()).rejects.toBe(failure);
	});

	it('does not notify an unsubscribed manager when retired physical cleanup fails', async () => {
		const handles = controlPhysicalCleanup();
		const f = fixture();
		await settle();
		const listener = vi.fn();
		const release = f.management.subscribe(listener);
		const disable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		await f.management.confirm(disable, { consent: true });
		await settle();
		release();
		release();
		listener.mockClear();
		const failure = new Error('Cleanup failure after unsubscribe');
		handles[0].gate.reject(failure);
		await settle();
		expect(listener).not.toHaveBeenCalled();
		await expect(f.session.shutdown()).rejects.toBe(failure);
	});

	it('releases a throwing failure listener and retains the physical error through shutdown', async () => {
		const handles = controlPhysicalCleanup();
		const f = fixture();
		await settle();
		const listenerFailure = new Error('Management listener failed');
		const listener = vi.fn((snapshot: BundledManagementSnapshot) => {
			if (snapshot.unavailable) {
				throw listenerFailure;
			}
		});
		const release = f.management.subscribe(listener);
		const disable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		await f.management.confirm(disable, { consent: true });
		await settle();
		listener.mockClear();
		const failure = new Error('Physical failure survives throwing observer');
		handles[0].gate.reject(failure);
		await settle();
		expect(listener).toHaveBeenCalledOnce();
		expect(listener.mock.calls[0][0]).toMatchObject({
			unavailable: true,
			adapterErrors: [{ placementId: 'workspace', message: failure.message }],
		});
		const fresh = vi.fn();
		const releaseFresh = f.management.subscribe(fresh);
		expect(fresh).toHaveBeenCalledOnce();
		expect(fresh.mock.calls[0][0]).toMatchObject({ unavailable: true });
		release();
		expect(() => f.management.subscribe(() => {})).toThrow();
		fresh.mockClear();
		const shutdown = f.session.shutdown();
		await expect(shutdown).rejects.toBe(failure);
		expect(f.session.shutdown()).toBe(shutdown);
		expect(fresh).not.toHaveBeenCalled();
		expect(listener).toHaveBeenCalledOnce();
		releaseFresh();
	});

	it('releases subscription capacity when immediate management delivery throws', async () => {
		const f = fixture();
		await settle();
		const failure = new Error('Initial management listener failed');
		expect(() =>
			f.management.subscribe(() => {
				throw failure;
			}),
		).toThrow('Status delivery failed');
		const listener = vi.fn();
		const release = f.management.subscribe(listener);
		expect(listener).toHaveBeenCalledOnce();
		expect(() => f.management.subscribe(() => {})).toThrow();
		release();
		await f.session.shutdown();
	});

	it('keeps one shutdown pending until physical cleanup settles and disposes only once', async () => {
		const handles = controlPhysicalCleanup();
		const f = fixture();
		await settle();
		expect(handles).toHaveLength(1);
		const shutdown = f.session.shutdown();
		const settled = observeSettlement(shutdown);
		expect(f.session.shutdown()).toBe(shutdown);
		await settle();
		expect(handles[0].dispose).toHaveBeenCalledOnce();
		expect(handles[0].whenCleanupSettled).toHaveBeenCalledOnce();
		expect(settled).not.toHaveBeenCalled();
		handles[0].gate.resolve();
		await shutdown;
		expect(f.session.shutdown()).toBe(shutdown);
		expect(f.dispose).toHaveBeenCalledOnce();
		expect(handles[0].dispose).toHaveBeenCalledOnce();
		expect(f.management.snapshot()).toMatchObject({ closed: true, adapterErrors: [] });
	});

	it('retains pending removal from a disabled activation after the provider is reenabled', async () => {
		const handles = controlPhysicalCleanup();
		const f = fixture();
		await settle();
		const disable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		await f.management.confirm(disable, { consent: true });
		const enable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'enabled',
		});
		await f.management.confirm(enable, { consent: true });
		expect(handles).toHaveLength(2);
		expect(f.assembly.host.list().every((row) => row.status === 'active')).toBe(true);
		const shutdown = f.session.shutdown();
		const settled = observeSettlement(shutdown);
		handles[1].gate.resolve();
		await settle();
		expect(settled).not.toHaveBeenCalled();
		handles[0].gate.resolve();
		await shutdown;
		for (const handle of handles) {
			expect(handle.dispose).toHaveBeenCalledOnce();
			expect(handle.whenCleanupSettled).toHaveBeenCalledOnce();
		}
		expect(f.dispose).toHaveBeenCalledOnce();
	});

	it('retains the first physical failure from a previous disable across reactivation and shutdown', async () => {
		const handles = controlPhysicalCleanup();
		const f = fixture();
		await settle();
		const disable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		await f.management.confirm(disable, { consent: true });
		const enable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'enabled',
		});
		await f.management.confirm(enable, { consent: true });
		expect(handles).toHaveLength(2);
		const outstanding = f.management.review({ kind: 'recheck' });
		const failure = new Error('Previous activation physical cleanup failed');
		handles[0].gate.reject(failure);
		await settle();
		expect(f.management.snapshot().unavailable).toBe(true);
		expect(f.management.snapshot().adapterErrors).toContainEqual({
			placementId: 'workspace',
			message: failure.message,
		});
		expect(() => f.management.review({ kind: 'recheck' })).toThrow('Plugin session unavailable');
		expect(() => f.management.confirm(outstanding, { consent: true })).toThrow(
			'Plugin session unavailable',
		);
		expect(() => f.session.prepareClose()).toThrow('Plugin session unavailable');
		const shutdown = f.session.shutdown();
		const settled = observeSettlement(shutdown);
		await settle();
		expect(settled).not.toHaveBeenCalled();
		handles[1].gate.reject(new Error('Later activation physical cleanup failed'));
		await expect(shutdown).rejects.toBe(failure);
		expect(f.session.shutdown()).toBe(shutdown);
		await expect(f.session.shutdown()).rejects.toBe(failure);
		expect(f.dispose).toHaveBeenCalledOnce();
	});

	it('waits for already-owned physical cleanup even when assembly disposal fails', async () => {
		const handles = controlPhysicalCleanup();
		const f = fixture({ failDispose: true });
		await settle();
		const disable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		await f.management.confirm(disable, { consent: true });
		const shutdown = f.session.shutdown();
		const settled = observeSettlement(shutdown);
		await settle();
		expect(f.dispose).toHaveBeenCalledOnce();
		expect(settled).not.toHaveBeenCalled();
		handles[0].gate.resolve();
		await expect(shutdown).rejects.toThrow('Injected assembly cleanup failure');
		expect(f.session.shutdown()).toBe(shutdown);
		expect(handles[0].dispose).toHaveBeenCalledOnce();
		expect(f.management.snapshot()).toMatchObject({ closed: true, unavailable: true });
	});

	it('drains all physical cleanup before retaining combined host and physical failures', async () => {
		const handles = controlPhysicalCleanup();
		const f = fixture({ failDispose: true });
		await settle();
		const disable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		await f.management.confirm(disable, { consent: true });
		const enable = f.management.review({
			kind: 'application-choice',
			component: provider,
			choice: 'enabled',
		});
		await f.management.confirm(enable, { consent: true });
		expect(handles).toHaveLength(2);
		const shutdown = f.session.shutdown();
		const settled = observeSettlement(shutdown);
		const physicalFailure = new Error('Physical cleanup also failed');
		handles[0].gate.reject(physicalFailure);
		await settle();
		expect(f.dispose).toHaveBeenCalledOnce();
		expect(settled).not.toHaveBeenCalled();
		handles[1].gate.resolve();
		const failure = await shutdown.catch((error: unknown) => error);
		expect(failure).toBeInstanceOf(AggregateError);
		expect(failure).toMatchObject({
			errors: [
				expect.objectContaining({ message: 'Injected assembly cleanup failure' }),
				physicalFailure,
			],
		});
		expect(f.session.shutdown()).toBe(shutdown);
		await expect(f.session.shutdown()).rejects.toBe(failure);
		expect(f.management.snapshot()).toMatchObject({ closed: true, unavailable: true });
		for (const handle of handles) {
			expect(handle.dispose).toHaveBeenCalledOnce();
			expect(handle.whenCleanupSettled).toHaveBeenCalledOnce();
		}
	});

	it('retains a synchronous service disposal failure while waiting for physical cleanup', async () => {
		const handles = controlPhysicalCleanup();
		const f = fixture();
		await settle();
		const failure = new Error('Synchronous service disposal failed');
		handles[0].dispose.mockImplementationOnce(() => {
			handles[0].disposeService();
			throw failure;
		});
		const shutdown = f.session.shutdown();
		const settled = observeSettlement(shutdown);
		await settle();
		expect(handles[0].dispose).toHaveBeenCalledOnce();
		expect(handles[0].whenCleanupSettled).toHaveBeenCalledOnce();
		expect(settled).not.toHaveBeenCalled();
		handles[0].gate.resolve();
		await expect(shutdown).rejects.toBe(failure);
		expect(f.session.shutdown()).toBe(shutdown);
		await expect(f.session.shutdown()).rejects.toBe(failure);
		expect(f.dispose).toHaveBeenCalledOnce();
		expect(handles[0].dispose).toHaveBeenCalledOnce();
		expect(f.management.snapshot()).toMatchObject({ closed: true, unavailable: true });
		expect(f.management.snapshot().adapterErrors).toContainEqual({
			placementId: 'workspace',
			message: failure.message,
		});
	});

	it('blocks replacement leases until real-session physical cleanup resolves', async () => {
		const handles = controlPhysicalCleanup();
		const create = vi.fn(() => fixture().session);
		const acquire = createBundledSessionOwner(create);
		const lease = await acquire();
		await settle();
		const release = lease.release();
		const replacement = acquire();
		const settled = observeSettlement(replacement);
		await settle();
		expect(create).toHaveBeenCalledOnce();
		expect(settled).not.toHaveBeenCalled();
		expect(lease.release()).toBe(release);
		handles[0].gate.resolve();
		await release;
		const next = await replacement;
		await settle();
		expect(create).toHaveBeenCalledTimes(2);
		expect(next.session).not.toBe(lease.session);
		handles[1].gate.resolve();
		await next.release();
	});

	it('poisons the lease on physical cleanup failure and rejects waiting and future replacements', async () => {
		const handles = controlPhysicalCleanup();
		const f = fixture();
		const create = vi.fn(() => f.session);
		const acquire = createBundledSessionOwner(create);
		const lease = await acquire();
		await settle();
		const release = lease.release();
		const replacement = acquire();
		const releaseSettled = observeSettlement(release);
		const replacementSettled = observeSettlement(replacement);
		await settle();
		expect(releaseSettled).not.toHaveBeenCalled();
		expect(replacementSettled).not.toHaveBeenCalled();
		const failure = new Error('Physical cleanup prevents replacement');
		handles[0].gate.reject(failure);
		await expect(release).rejects.toBe(failure);
		await expect(replacement).rejects.toBe(failure);
		expect(lease.release()).toBe(release);
		await expect(acquire()).rejects.toBe(failure);
		await expect(acquire()).rejects.toBe(failure);
		expect(f.management.snapshot()).toMatchObject({ closed: true, unavailable: true });
		expect(f.management.snapshot().adapterErrors).toContainEqual({
			placementId: 'workspace',
			message: failure.message,
		});
		expect(create).toHaveBeenCalledOnce();
		expect(f.dispose).toHaveBeenCalledOnce();
		expect(handles[0].dispose).toHaveBeenCalledOnce();
	});
});

describe('bundled workspace session lease', () => {
	it('rejects overlapping acquisition and creates fresh enabled intent after successful teardown', async () => {
		const create = vi.fn(() => fixture().session);
		const acquire = createBundledSessionOwner(create);
		const first = await acquire();
		await settle();
		await expect(acquire()).rejects.toThrow('already owns');
		expect(create).toHaveBeenCalledOnce();
		const disable = first.session.management.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'disabled',
		});
		await first.session.management.confirm(disable, { consent: true });
		const oldAssociation = first.session.management.snapshot().planning.source.association;
		const released = first.release();
		expect(first.release()).toBe(released);
		await released;
		const replacement = await acquire();
		await settle();
		expect(create).toHaveBeenCalledTimes(2);
		expect(replacement.session).not.toBe(first.session);
		expect(choice(replacement.session.management.snapshot(), consumer.packageId)).toBe('enabled');
		expect(replacement.session.management.snapshot().planning.source.association).not.toBe(
			oldAssociation,
		);
		await first.release();
		await expect(acquire()).rejects.toThrow('already owns');
		await replacement.release();
	});

	it('waits for teardown completion and admits only one of two waiting remounts', async () => {
		let finish!: () => void;
		const gate = new Promise<void>((resolve) => {
			finish = resolve;
		});
		const firstFixture = fixture();
		const shutdown = firstFixture.session.shutdown.bind(firstFixture.session);
		vi.spyOn(firstFixture.session, 'shutdown').mockImplementation(() =>
			shutdown().then(() => gate),
		);
		const create = vi
			.fn()
			.mockImplementationOnce(() => firstFixture.session)
			.mockImplementation(() => fixture().session);
		const acquire = createBundledSessionOwner(create);
		const first = await acquire();
		await settle();
		const release = first.release();
		const firstWaiting = acquire();
		const secondWaiting = acquire();
		const results = Promise.allSettled([firstWaiting, secondWaiting]);
		await settle();
		expect(create).toHaveBeenCalledOnce();
		finish();
		await release;
		const settled = await results;
		expect(settled.map((result) => result.status)).toEqual(['fulfilled', 'rejected']);
		expect(create).toHaveBeenCalledTimes(2);
		if (settled[0].status === 'fulfilled') {
			await settled[0].value.release();
		}
	});

	it('retains a poisoned lease after real-session cleanup failure and refuses every replacement', async () => {
		const f = fixture({ failDispose: true });
		const create = vi.fn(() => f.session);
		const acquire = createBundledSessionOwner(create);
		const lease = await acquire();
		await settle();
		const release = lease.release();
		await expect(release).rejects.toThrow('Injected assembly cleanup failure');
		expect(lease.release()).toBe(release);
		expect(f.session.management.snapshot()).toMatchObject({ closed: true, unavailable: true });
		expect(f.session.management.snapshot().planning.windows).toHaveLength(1);
		await expect(acquire()).rejects.toThrow('Injected assembly cleanup failure');
		await expect(acquire()).rejects.toThrow('Injected assembly cleanup failure');
		expect(create).toHaveBeenCalledOnce();
		expect(f.dispose).toHaveBeenCalledOnce();
	});
});
