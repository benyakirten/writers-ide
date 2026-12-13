import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { BarItemRegistry } from '../editor/state/bar-item-registry.svelte';
import { TabStateRegistry } from '../editor/state/tab-state-registry.svelte';
import { workQueue } from '../editor/state/work-queue.svelte';
import { createApplicationComponentHost } from './application-component-host.svelte';
import {
	BundledApplicationSession,
	createBundledSessionOwner,
} from './bundled-application-session';
import type { BundledManagementSnapshot } from './bundled-management';
import {
	BUNDLED_WORD_PROCESSING_IDENTITY as provider,
	BUNDLED_BASIC_MENU_IDENTITY as consumer,
	BUNDLED_BASIC_MENU_PLACEMENT_ID as placement,
} from './bundled-identities';

type Assembly = ReturnType<typeof createApplicationComponentHost>;
type SessionOptions = NonNullable<ConstructorParameters<typeof BundledApplicationSession>[0]>;
type AssemblyOptions = Parameters<NonNullable<SessionOptions['createAssembly']>>[0];
type FixtureOptions = { failRegistration?: boolean; failDispose?: boolean };
const cleanups: (() => Promise<void>)[] = [];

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
	for (const cleanup of cleanups.splice(0).reverse()) {
		await cleanup();
	}
	vi.restoreAllMocks();
	flushSync();
});

describe('bundled application session', () => {
	it('starts both actual bundled components with one assembly and no feature-owned editor view', async () => {
		const f = fixture();
		await settle();
		const snapshot = f.management.snapshot();
		expect(f.createAssembly).toHaveBeenCalledOnce();
		expect(f.assembly.host.list().map((row) => row.status)).toEqual(['active', 'active']);
		expect(snapshot).toMatchObject({
			unavailable: false,
			closed: false,
			pending: false,
			adapterErrors: [],
		});
		expect(snapshot.planning.windows).toEqual([
			{ id: 'workspace', name: 'Workspace', openings: [] },
		]);
		expect(snapshot.planning.instances).toHaveLength(2);
		expect(snapshot.planning.instances.every((row) => row.status === 'active')).toBe(true);
		expect(choice(snapshot, provider.packageId)).toBe('enabled');
		expect(choice(snapshot, consumer.packageId)).toBe('enabled');
		expect(Object.keys(f.bars.items)).toEqual([placement]);
		expect(f.bars.size(placement, false)).toBe(2);
		expect(f.bars.size(placement, true)).toBe(1);
		expect(Object.keys(f.views.items)).toEqual([]);
		expect(Object.isFrozen(snapshot)).toBe(true);
		expect(Object.isFrozen(snapshot.adapterErrors)).toBe(true);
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
		expect(Object.keys(f.bars.items)).toEqual([placement]);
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
		expect(result.instances.map((row) => row.outcome)).toEqual(['stopped', 'stopped']);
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
		expect(Object.keys(f.bars.items)).toEqual([placement]);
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
