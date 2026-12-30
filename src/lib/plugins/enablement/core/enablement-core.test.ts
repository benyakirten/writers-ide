// @vitest-environment node
import { describe, expect, it, vi } from 'vitest';
import { createHost } from '../../../../../packages-js/plugins/host/command-component-fixture';
import type { FrontendContext } from '@writers-ide/plugins';
import {
	captureBundledPlanningCatalog,
	captureBundledPlanningSnapshot,
	BundledEnablementPlanner,
	EnablementCoreCoordinator,
	type BundledPlanningSnapshot,
	type EnablementCoreOptions,
	type PlanningCatalog,
	type EnablementSource,
	type LiveSourceEvent,
	type LiveWriteAdmission,
	type LiveWriteResult,
} from './enablement-core';
import { extendBundledSessionCatalog } from './enablement-core-catalog';
import type { EnablementChoiceChange, EnablementInstanceTarget } from '../planner/model';

const provider = { packageId: '@writers-ide/word-processing', componentId: 'editor' } as const;
const consumer = { packageId: '@writers-ide/basic-menu', componentId: 'toolbar' } as const;
const api = { id: 'writers-ide.word-processing', major: 1 } as const;
function catalogInput(): PlanningCatalog {
	const components = [provider, consumer].map((identity) => ({
		...identity,
		displayName: identity.componentId,
		description: 'Bundled feature',
		scope: 'application' as const,
		entry: identity.componentId,
		styles: [],
		runtimeProfile: 'bundled',
		defaultEnabled: true,
		capabilities: identity === provider ? [] : ['contributions.toolbar' as const],
		permissions: [],
		provides: identity === provider ? [api] : [],
		commands: [],
		dependencies:
			identity === provider
				? []
				: [
						{
							alias: 'editor',
							provider,
							version: '>=0.1.0 <1.0.0',
							optional: false,
							binding: 'instance' as const,
							apis: [api],
							commands: [],
						},
					],
	}));
	return {
		supportedProfiles: ['bundled'],
		packages: [provider, consumer].map(({ packageId }) => ({
			packageId,
			version: '0.1.0',
			displayName: packageId,
			description: 'Bundled feature',
		})),
		components,
		resolution: {
			components: components.map((component) => ({
				packageId: component.packageId,
				componentId: component.componentId,
				blockers: [],
				dependencies: component.dependencies.map(({ alias }) => ({
					alias,
					binding: 'same-window' as const,
					issues: [],
				})),
			})),
			requiredOrder: [provider, consumer],
			requiredCycles: [],
		},
	};
}
function staticCatalogInput(): PlanningCatalog {
	const input = catalogInput();
	const components = input.components.map((component) => ({
		...component,
		entry:
			component.packageId === provider.packageId ? 'bundled-word-processing' : 'bundled-basic-menu',
	}));
	return { ...input, components };
}
function initial(catalog = captureBundledPlanningCatalog(catalogInput())): BundledPlanningSnapshot {
	const identities = catalog.components.map(({ packageId, componentId }) => ({
		packageId,
		componentId,
	}));
	return captureBundledPlanningSnapshot({
		complete: true,
		source: { association: 'session', revision: 0 },
		catalog,
		provenance: { kind: 'bundled', catalog },
		projects: [],
		windows: [],
		overrides: [],
		instances: [],
		applications: identities.map((identity) => ({ ...identity, choice: 'enabled' })),
		prerequisites: identities.map((identity) => ({
			...identity,
			projectId: null,
			blockers: [],
		})),
		retryPolicy: 'automatic',
	});
}
class TestSource implements EnablementSource<BundledPlanningSnapshot> {
	available = true;
	value = initial();
	listener: ((event: LiveSourceEvent) => void) | null = null;
	writes = 0;
	completion: Promise<LiveWriteResult> | null = null;
	readFailure = false;
	read(): BundledPlanningSnapshot {
		if (this.readFailure) {
			throw new Error('Injected source capture failure');
		}
		return this.value;
	}
	subscribe(listener: (event: LiveSourceEvent) => void): () => void {
		this.listener = listener;
		return () => {
			this.listener = null;
		};
	}
	admit(
		expected: BundledPlanningSnapshot['source'],
		owner: object,
		changes: readonly EnablementChoiceChange[] = [],
	): LiveWriteAdmission {
		if (
			!this.available ||
			expected.association !== this.value.source.association ||
			expected.revision !== this.value.source.revision ||
			changes.some(
				(change) =>
					change.projectId !== null ||
					!this.value.applications.some(
						(row) => row.packageId === change.component.packageId && row.choice === change.before,
					),
			)
		) {
			return { accepted: false };
		}
		this.writes++;
		this.value = captureBundledPlanningSnapshot({
			...this.value,
			source: { ...expected, revision: expected.revision + 1 },
			applications: this.value.applications.map((row) => {
				const change = changes.find((change) => change.component.packageId === row.packageId);
				return change ? { ...row, choice: change.after } : row;
			}),
		});
		this.listener?.({ owner, replaced: false });
		return {
			accepted: true,
			completion: this.completion ?? Promise.resolve({ status: 'saved-to-memory' }),
		};
	}
}
async function tick(): Promise<void> {
	for (let index = 0; index < 12; index++) {
		await Promise.resolve();
	}
}
function fixture(failProvider = false, onActivate?: (componentId: string) => void) {
	const source = new TestSource();
	const calls: string[] = [];
	let fail = failProvider;
	let disposeFailure = false;
	let host!: ReturnType<typeof createHost>;
	const coordinator = new EnablementCoreCoordinator({
		source,
		entries: [provider, consumer].map((identity) => ({
			...identity,
			entry: identity.componentId,
			implementation: {
				activate(context: FrontendContext<unknown>) {
					calls.push(identity.componentId);
					onActivate?.(identity.componentId);
					if (identity === provider) {
						if (fail) {
							throw new Error('Setup failed');
						}
						context.apis.provide(api, () => ({}));
					}
				},
			},
		})),
		createAssembly({ recordSetup }) {
			host = createHost({ recordSetup });
			return {
				host,
				dispose() {
					if (disposeFailure) {
						throw new Error('Cleanup failed');
					}
					host.dispose();
				},
			};
		},
	});
	return {
		source,
		calls,
		coordinator,
		get host() {
			return host;
		},
		recover() {
			fail = false;
		},
		failDispose() {
			disposeFailure = true;
		},
	};
}
function deferWrites(source: TestSource) {
	let finish!: (result: LiveWriteResult) => void;
	source.completion = new Promise<LiveWriteResult>((resolve) => {
		finish = resolve;
	});
	return finish;
}

function setPrerequisite(
	source: TestSource,
	component: typeof provider | typeof consumer,
	blocked: boolean,
	notify = true,
): void {
	source.value = captureBundledPlanningSnapshot({
		...source.value,
		source: { ...source.value.source, revision: source.value.source.revision + 1 },
		prerequisites: source.value.prerequisites.map((row) =>
			row.componentId === component.componentId
				? { ...row, blockers: blocked ? ['entry-unavailable'] : [] }
				: row,
		),
	});
	if (notify) {
		source.listener?.({ owner: null, replaced: false });
	}
}

function target(
	component: { packageId: string; componentId: string } = consumer,
): EnablementInstanceTarget {
	return { ...component, projectId: null, windowId: 'workspace', openingId: null };
}

describe('bundled source-neutral boundaries', () => {
	it('extends only the captured static V1 graph and never accepts caller-supplied additions', () => {
		const staticInput = staticCatalogInput();
		const base = captureBundledPlanningCatalog(staticInput);
		const extended = extendBundledSessionCatalog(base);
		expect(base.components).toHaveLength(2);
		expect(extended.components).toHaveLength(4);
		expect(() => extendBundledSessionCatalog(staticInput)).toThrow();
		expect(() =>
			extendBundledSessionCatalog(captureBundledPlanningCatalog(catalogInput())),
		).toThrow();
		expect(() => extendBundledSessionCatalog(extended)).toThrow();
		expect(() => captureBundledPlanningCatalog(extended)).toThrow();
	});
	it('captures only approved metadata with immutable catalog-lifetime provenance', () => {
		const input = catalogInput();
		const catalog = captureBundledPlanningCatalog(input);
		const snapshot = initial(catalog);
		expect(snapshot.catalog).toBe(catalog);
		expect(snapshot.provenance.catalog).toBe(catalog);
		expect(Object.isFrozen(catalog.components[0])).toBe(true);
		expect(Object.isFrozen(input)).toBe(false);
		expect(snapshot).not.toHaveProperty('artifacts');
		expect(catalog).not.toHaveProperty('fingerprints');
		expect(catalog).not.toHaveProperty('caseId');
	});
	it('rejects fabricated provenance, extra fields and catalog accessors without invoking them', () => {
		const snapshot = initial();
		expect(() =>
			captureBundledPlanningSnapshot({ ...snapshot, catalog: catalogInput() }),
		).toThrow();
		expect(() => captureBundledPlanningSnapshot({ ...snapshot, artifacts: [] })).toThrow();
		expect(() => captureBundledPlanningCatalog({ ...catalogInput(), fingerprints: [] })).toThrow();
		let calls = 0;
		const input = catalogInput();
		Object.defineProperty(input.components[0], 'dependencies', {
			get() {
				calls++;
				return [];
			},
		});
		expect(() => captureBundledPlanningCatalog(input)).toThrow();
		expect(calls).toBe(0);
	});
	it('rejects altered declarations, bindings, versions, incomplete coverage and excessive session facts', () => {
		const input = catalogInput();
		expect(() =>
			captureBundledPlanningCatalog({
				...input,
				components: [input.components[0], input.components[0]],
			}),
		).toThrow();
		expect(() =>
			captureBundledPlanningCatalog({
				...input,
				packages: input.packages.map((row) => ({ ...row, version: '2.0.0' })),
			}),
		).toThrow();
		expect(() =>
			captureBundledPlanningCatalog({
				...input,
				resolution: { ...input.resolution, requiredOrder: [consumer, provider] },
			}),
		).toThrow();
		const snapshot = initial();
		expect(() =>
			captureBundledPlanningSnapshot({
				...snapshot,
				projects: [{ id: 'project', name: 'Project' }],
			}),
		).toThrow();
		expect(() => captureBundledPlanningSnapshot({ ...snapshot, retryPolicy: 'manual' })).toThrow();
		expect(() => captureBundledPlanningSnapshot({ ...snapshot, applications: [] })).toThrow();
	});
	it('binds reviews to the actual catalog object, not equivalent metadata', () => {
		const planner = new BundledEnablementPlanner(initial());
		const preview = planner.preview({ kind: 'recheck' });
		const comparison = planner.compare(preview, new BundledEnablementPlanner(initial()));
		expect(comparison.reason).toBe('association-changed');
	});
});

describe('reversible bundled close preparation', () => {
	it('holds admission immediately, reuses one frozen handle and retires the unconfirmed review', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const review = f.coordinator.review({ kind: 'recheck' });
		const before = f.coordinator.status().planning;
		const preparation = f.coordinator.prepareClose();
		expect(Object.isFrozen(preparation)).toBe(true);
		expect(f.coordinator.prepareClose()).toBe(preparation);
		expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow();
		expect(() => f.coordinator.confirm(review, { consent: true })).toThrow();
		expect(() => f.coordinator.setPolicy('automatic')).toThrow();
		expect(() => f.coordinator.openWindow('second', 'Second')).toThrow();
		expect(() => f.coordinator.openProject('workspace', 'project')).toThrow();
		await preparation.settled;
		expect(f.coordinator.prepareClose()).toBe(preparation);
		expect(f.coordinator.status()).toMatchObject({ closed: false, unavailable: false });
		expect(f.coordinator.status().planning.instances).toEqual(before.instances);
		expect(f.source.writes).toBe(0);
		preparation.resume();
		expect(() => f.coordinator.confirm(review, { consent: true })).toThrow();
		const fresh = f.coordinator.review({ kind: 'recheck' });
		await f.coordinator.confirm(fresh, { consent: true });
		await f.coordinator.shutdown();
	});

	it('suppresses already queued startup and explicit rechecks until resume', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		const preparation = f.coordinator.prepareClose();
		f.coordinator.recheck();
		await preparation.settled;
		await tick();
		expect(f.calls).toEqual([]);
		expect(f.coordinator.status().unavailable).toBe(false);
		preparation.resume();
		await tick();
		expect(f.calls).toEqual(['editor', 'toolbar']);
		expect(f.source.writes).toBe(0);
		await f.coordinator.shutdown();
	});

	it('finishes a delayed admitted start but holds newly eligible dependent recovery until resume', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const disable = f.coordinator.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		await f.coordinator.confirm(disable, { consent: true });
		setPrerequisite(f.source, consumer, true);
		await tick();
		const enable = f.coordinator.review({
			kind: 'application-choice',
			component: provider,
			choice: 'enabled',
		});
		expect(enable.starts.map((row) => row.componentId)).toEqual(['editor']);
		const finish = deferWrites(f.source);
		const action = f.coordinator.confirm(enable, { consent: true });
		// Change physical eligibility without an external-choice notification cancelling the action.
		setPrerequisite(f.source, consumer, false, false);
		const preparation = f.coordinator.prepareClose();
		const settled = vi.fn();
		void preparation.settled.then(settled);
		await tick();
		expect(settled).not.toHaveBeenCalled();
		expect(f.coordinator.status().pending).toBe(true);
		expect(f.calls).toEqual(['editor', 'toolbar']);
		finish({ status: 'saved-to-memory' });
		const result = await action;
		expect(result.write).toBe('saved-to-memory');
		expect(result.instances).toContainEqual(
			expect.objectContaining({
				componentId: 'editor',
				outcome: 'started',
			}),
		);
		await preparation.settled;
		await tick();
		expect(f.calls).toEqual(['editor', 'toolbar', 'editor']);
		const instances = f.coordinator.status().planning.instances;
		expect(instances).toHaveLength(2);
		expect(instances).toEqual(
			expect.arrayContaining([
				expect.objectContaining({ ...provider, status: 'active' }),
				expect.objectContaining({ ...consumer, status: 'inactive' }),
			]),
		);
		preparation.resume();
		await tick();
		expect(f.calls).toEqual(['editor', 'toolbar', 'editor', 'toolbar']);
		expect(f.source.writes).toBe(2);
		await f.coordinator.shutdown();
	});

	it('finishes the authorized cascade stops of a delayed admitted action before settling', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const finish = deferWrites(f.source);
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		const action = f.coordinator.confirm(review, { consent: true });
		const preparation = f.coordinator.prepareClose();
		await tick();
		expect(f.coordinator.status().pending).toBe(true);
		expect(f.host.list().every((row) => row.status === 'active')).toBe(true);
		finish({ status: 'saved-to-memory' });
		const result = await action;
		expect(result.instances.map((row) => row.outcome)).toEqual(['stopped', 'stopped']);
		await preparation.settled;
		expect(f.host.list().every((row) => row.status !== 'active')).toBe(true);
		preparation.resume();
		await tick();
		expect(f.calls).toEqual(['editor', 'toolbar']);
		await f.coordinator.shutdown();
	});

	it('settles after the synchronous host stack and refuses reentrant resume from setup', async () => {
		let preparation!: ReturnType<EnablementCoreCoordinator['prepareClose']>;
		let inSetup = false;
		const settled = vi.fn();
		function prepareDuringSetup(componentId: string): void {
			if (componentId !== 'editor') {
				return;
			}
			inSetup = true;
			preparation = f.coordinator.prepareClose();
			void preparation.settled.then(() => settled(inSetup));
			expect(settled).not.toHaveBeenCalled();
			expect(() => preparation.resume()).toThrow();
			inSetup = false;
		}
		const f = fixture(false, prepareDuringSetup);
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		await preparation.settled;
		expect(settled).toHaveBeenCalledExactlyOnceWith(false);
		expect(f.coordinator.status().unavailable).toBe(false);
		preparation.resume();
		await tick();
		expect(f.calls).toEqual(['editor', 'toolbar']);
		await f.coordinator.shutdown();
	});

	it('reconciles silent prerequisite recovery on resume after blocked startup has become idle', async () => {
		const f = fixture();
		setPrerequisite(f.source, provider, true, false);
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		expect(f.calls).toEqual([]);
		expect(f.coordinator.status().pending).toBe(false);
		expect(f.host.list()).toHaveLength(2);
		expect(f.host.list().every((row) => row.status !== 'active')).toBe(true);
		const preparation = f.coordinator.prepareClose();
		await preparation.settled;
		await tick();
		setPrerequisite(f.source, provider, false, false);
		await tick();
		expect(f.calls).toEqual([]);
		preparation.resume();
		await tick();
		expect(f.calls).toEqual(['editor', 'toolbar']);
		expect(f.host.list().every((row) => row.status === 'active')).toBe(true);
		expect(f.source.writes).toBe(0);
		await f.coordinator.shutdown();
	});

	it('runs cascade safety during delayed action settlement and holds recovery until resume', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const finish = deferWrites(f.source);
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'disabled',
		});
		const action = f.coordinator.confirm(review, { consent: true });
		const preparation = f.coordinator.prepareClose();
		const settled = vi.fn();
		void preparation.settled.then(settled);
		setPrerequisite(f.source, provider, true);
		await tick();
		expect(f.host.list()).toHaveLength(2);
		expect(f.host.list().every((row) => row.status !== 'active')).toBe(true);
		expect(f.coordinator.status().pending).toBe(true);
		expect(settled).not.toHaveBeenCalled();
		setPrerequisite(f.source, provider, false);
		await tick();
		expect(f.calls).toEqual(['editor', 'toolbar']);
		expect(f.host.list().every((row) => row.status !== 'active')).toBe(true);
		expect(f.coordinator.status().pending).toBe(true);
		expect(settled).not.toHaveBeenCalled();
		finish({ status: 'saved-to-memory' });
		const result = await action;
		expect(result.write).toBe('saved-to-memory');
		expect(result.instances).toContainEqual(
			expect.objectContaining({ ...consumer, outcome: 'stopped' }),
		);
		await preparation.settled;
		await tick();
		expect(f.coordinator.status().pending).toBe(false);
		expect(f.calls).toEqual(['editor', 'toolbar']);
		expect(f.host.list().every((row) => row.status !== 'active')).toBe(true);
		preparation.resume();
		await tick();
		expect(f.calls).toEqual(['editor', 'toolbar', 'editor']);
		const instances = f.coordinator.status().planning.instances;
		expect(instances).toHaveLength(2);
		expect(instances).toEqual(
			expect.arrayContaining([
				expect.objectContaining({ ...provider, status: 'active' }),
				expect.objectContaining({ ...consumer, status: 'inactive' }),
			]),
		);
		expect(f.source.writes).toBe(1);
		await f.coordinator.shutdown();
	});

	it('keeps stop-only safety live and retains automatic prerequisite recovery for resume', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const preparation = f.coordinator.prepareClose();
		await preparation.settled;
		setPrerequisite(f.source, provider, true);
		await tick();
		expect(
			f.coordinator.status().planning.instances.every((row) => row.status === 'inactive'),
		).toBe(true);
		setPrerequisite(f.source, provider, false);
		await tick();
		expect(f.calls).toEqual(['editor', 'toolbar']);
		expect(f.source.listener).not.toBeNull();
		expect(f.coordinator.status().unavailable).toBe(false);
		preparation.resume();
		await tick();
		expect(f.calls).toEqual(['editor', 'toolbar', 'editor', 'toolbar']);
		expect(f.source.writes).toBe(0);
		await f.coordinator.shutdown();
	});

	it.each(['settlement', 'resume'] as const)(
		'refreshes silent prerequisite changes during %s before releasing safety',
		async (checkpoint) => {
			const f = fixture();
			f.coordinator.openWindow('workspace', 'Workspace');
			await tick();
			const preparation = f.coordinator.prepareClose();
			if (checkpoint === 'resume') {
				await preparation.settled;
			}
			setPrerequisite(f.source, provider, true, false);
			if (checkpoint === 'settlement') {
				await preparation.settled;
			} else {
				preparation.resume();
			}
			expect(f.host.list().every((row) => row.status !== 'active')).toBe(true);
			expect(f.calls).toEqual(['editor', 'toolbar']);
			if (checkpoint === 'settlement') {
				preparation.resume();
			}
			await f.coordinator.shutdown();
		},
	);

	it('cancels settlement without cancelling the delayed action and cannot release a newer preparation', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const finish = deferWrites(f.source);
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'disabled',
		});
		const action = f.coordinator.confirm(review, { consent: true });
		const first = f.coordinator.prepareClose();
		const rejected = expect(first.settled).rejects.toThrow();
		first.resume();
		expect(f.coordinator.status().pending).toBe(true);
		const second = f.coordinator.prepareClose();
		expect(second).not.toBe(first);
		expect(() => first.resume()).toThrow(/stale/i);
		expect(f.coordinator.prepareClose()).toBe(second);
		expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow();
		finish({ status: 'saved-to-memory' });
		expect((await action).write).toBe('saved-to-memory');
		await rejected;
		await second.settled;
		const instances = f.coordinator.status().planning.instances;
		expect(instances).toHaveLength(2);
		expect(instances).toEqual(
			expect.arrayContaining([
				expect.objectContaining({ ...provider, status: 'active' }),
				expect.objectContaining({ ...consumer, status: 'inactive' }),
			]),
		);
		second.resume();
		expect(() => second.resume()).toThrow(/stale/i);
		await f.coordinator.shutdown();
	});

	it('lets cancellation reopen admission while the original delayed action remains owned', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const finish = deferWrites(f.source);
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'disabled',
		});
		const action = f.coordinator.confirm(review, { consent: true });
		const preparation = f.coordinator.prepareClose();
		const rejected = expect(preparation.settled).rejects.toThrow();
		preparation.resume();
		expect(f.coordinator.status().pending).toBe(true);
		finish({ status: 'saved-to-memory' });
		expect((await action).instances).toContainEqual(
			expect.objectContaining({
				componentId: 'toolbar',
				outcome: 'stopped',
			}),
		);
		await rejected;
		const fresh = f.coordinator.review({ kind: 'recheck' });
		await f.coordinator.confirm(fresh, { consent: true });
		await f.coordinator.shutdown();
	});

	it('makes shutdown stronger than an unsettled preparation and drains the owned action', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const finish = deferWrites(f.source);
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'disabled',
		});
		const action = f.coordinator.confirm(review, { consent: true });
		const preparation = f.coordinator.prepareClose();
		const rejected = expect(preparation.settled).rejects.toThrow();
		const shutdown = f.coordinator.shutdown();
		expect(() => preparation.resume()).toThrow();
		expect(f.source.listener).not.toBeNull();
		finish({ status: 'saved-to-memory' });
		await action;
		await rejected;
		await shutdown;
		expect(() => preparation.resume()).toThrow();
		expect(f.coordinator.status().closed).toBe(true);
		expect(f.source.listener).toBeNull();
	});

	it('retains failed cleanup ownership instead of allowing preparation to reverse shutdown', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const preparation = f.coordinator.prepareClose();
		await preparation.settled;
		f.failDispose();
		const shutdown = f.coordinator.shutdown();
		await expect(shutdown).rejects.toThrow('Cleanup failed');
		expect(() => preparation.resume()).toThrow();
		expect(f.coordinator.shutdown()).toBe(shutdown);
		expect(f.coordinator.status()).toMatchObject({ closed: true, unavailable: true });
		expect(f.coordinator.status().planning.windows).toHaveLength(1);
		expect(f.source.listener).not.toBeNull();
	});

	it('rejects settlement after an uncertain admitted write and retains closed admission', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const finish = deferWrites(f.source);
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'disabled',
		});
		const action = f.coordinator.confirm(review, { consent: true });
		const preparation = f.coordinator.prepareClose();
		const rejected = expect(preparation.settled).rejects.toThrow();
		finish({ status: 'unknown' });
		expect((await action).write).toBe('unknown');
		await rejected;
		expect(() => preparation.resume()).toThrow();
		expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow();
		expect(f.coordinator.status()).toMatchObject({ closed: false, unavailable: true });
		expect(f.source.listener).not.toBeNull();
		await f.coordinator.shutdown();
	});

	it('latches a failed preparation capture even without a status read before source recovery', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const preparation = f.coordinator.prepareClose();
		await preparation.settled;
		f.source.readFailure = true;
		expect(() => preparation.resume()).toThrow();
		f.source.readFailure = false;
		expect(() => preparation.resume()).toThrow();
		expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow();
		expect(f.coordinator.status().unavailable).toBe(true);
		await f.coordinator.shutdown();
	});

	it.each(['settlement', 'resume'] as const)(
		'retains a capture failure discovered during %s',
		async (checkpoint) => {
			const f = fixture();
			f.coordinator.openWindow('workspace', 'Workspace');
			await tick();
			const before = f.coordinator.status().planning;
			const preparation = f.coordinator.prepareClose();
			if (checkpoint === 'resume') {
				await preparation.settled;
			}
			f.source.readFailure = true;
			if (checkpoint === 'settlement') {
				await expect(preparation.settled).rejects.toThrow();
			} else {
				expect(() => preparation.resume()).toThrow();
			}
			expect(f.coordinator.status()).toMatchObject({
				planningCurrent: false,
				unavailable: true,
				closed: false,
			});
			expect(f.coordinator.status().planning).toEqual(before);
			f.source.readFailure = false;
			expect(() => preparation.resume()).toThrow();
			expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow();
			expect(f.source.listener).not.toBeNull();
			await f.coordinator.shutdown();
		},
	);

	it.each(['settlement', 'resume'] as const)(
		'does not release admission when the source becomes unavailable during %s',
		async (checkpoint) => {
			const f = fixture();
			f.coordinator.openWindow('workspace', 'Workspace');
			await tick();
			const preparation = f.coordinator.prepareClose();
			if (checkpoint === 'resume') {
				await preparation.settled;
			}
			f.source.available = false;
			if (checkpoint === 'settlement') {
				await expect(preparation.settled).rejects.toThrow();
			}
			expect(() => preparation.resume()).toThrow();
			f.source.available = true;
			expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow();
			expect(f.coordinator.prepareClose()).toBe(preparation);
			await f.coordinator.shutdown();
		},
	);
});

describe('bundled close preparation owner health', () => {
	it.each(['settlement', 'resume'] as const)(
		'retains admission when host observation becomes unhealthy during %s',
		async (checkpoint) => {
			const f = fixture();
			f.coordinator.openWindow('workspace', 'Workspace');
			await tick();
			const preparation = f.coordinator.prepareClose();
			if (checkpoint === 'resume') {
				await preparation.settled;
			}
			const health = vi.spyOn(f.host, 'setupObservationHealthy', 'get').mockReturnValue(false);
			try {
				if (checkpoint === 'settlement') {
					await expect(preparation.settled).rejects.toThrow();
				}
				expect(() => preparation.resume()).toThrow();
				expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow();
				expect(f.coordinator.status().unavailable).toBe(true);
				expect(f.source.listener).not.toBeNull();
			} finally {
				health.mockRestore();
				await f.coordinator.shutdown();
			}
		},
	);
});

describe('shared bundled execution', () => {
	it('reserves exactly the validated session catalog slots and requires every static entry', async () => {
		const base = captureBundledPlanningCatalog(staticCatalogInput());
		const catalog = extendBundledSessionCatalog(base);
		const source = new TestSource();
		source.value = initial(catalog);
		const entries = catalog.components.map(({ packageId, componentId, entry }) => ({
			packageId,
			componentId,
			entry,
			implementation: {
				activate(context: FrontendContext<unknown>) {
					if (packageId === provider.packageId) {
						context.apis.provide(api, () => ({}));
					}
				},
			},
		}));
		const options: EnablementCoreOptions<unknown> = {
			source,
			entries,
			createAssembly({ recordSetup }) {
				const host = createHost({ recordSetup });
				return { host, dispose: () => host.dispose() };
			},
		};
		expect(
			() => new EnablementCoreCoordinator({ ...options, entries: entries.slice(0, 2) }),
		).toThrow('static entries must match the catalog');
		const coordinator = new EnablementCoreCoordinator(options);
		try {
			coordinator.openWindow('workspace', 'Workspace');
			await tick();
			const { instances } = coordinator.status().planning;
			expect(instances.map((row) => row.status)).toEqual(['active', 'active', 'active', 'active']);
		} finally {
			await coordinator.shutdown();
		}
	});
	it('starts provider first, preserves dependent intent on cascade and restores it on provider enable', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		expect(f.calls).toEqual(['editor', 'toolbar']);
		expect(() => f.coordinator.openWindow('second', 'Second')).toThrow();
		expect(() => f.coordinator.openProject('workspace', 'project')).toThrow();
		const disable = f.coordinator.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		expect(disable.requiresConsent).toBe(true);
		expect(disable.stops.map((row) => row.componentId)).toEqual(['toolbar', 'editor']);
		const result = await f.coordinator.confirm(disable, { consent: true });
		expect(result.write).toBe('saved-to-memory');
		expect(result.instances.map((row) => row.outcome)).toEqual(['stopped', 'stopped']);
		expect(f.source.read().applications.find((row) => row.componentId === 'toolbar')!.choice).toBe(
			'enabled',
		);
		const enable = f.coordinator.review({
			kind: 'application-choice',
			component: provider,
			choice: 'enabled',
		});
		await f.coordinator.confirm(enable, { consent: true });
		expect(f.calls).toEqual(['editor', 'toolbar', 'editor', 'toolbar']);
		await f.coordinator.shutdown();
		expect(f.source.listener).toBeNull();
	});
	it('never retries a failed provider implicitly through consumer Retry', async () => {
		const f = fixture(true);
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		expect(f.calls).toEqual(['editor']);
		f.recover();
		const consumerRetry = f.coordinator.review({ kind: 'retry', instance: target() });
		expect(consumerRetry.starts).toEqual([]);
		await f.coordinator.confirm(consumerRetry, { consent: true });
		expect(f.calls).toEqual(['editor']);
		const providerRetry = f.coordinator.review({ kind: 'retry', instance: target(provider) });
		await f.coordinator.confirm(providerRetry, { consent: true });
		await tick();
		expect(f.calls).toEqual(['editor', 'editor', 'toolbar']);
		expect(f.source.writes).toBe(0);
		await f.coordinator.shutdown();
	});
	it('cancels reviews and rejects copied, stale and changes-away-and-back confirmations', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'disabled',
		});
		expect(() => f.coordinator.confirm({ ...review }, { consent: true })).toThrow();
		f.coordinator.cancelReview(review);
		expect(() => f.coordinator.confirm(review, { consent: true })).toThrow();
		const stale = f.coordinator.review({ kind: 'recheck' });
		f.source.value = captureBundledPlanningSnapshot({
			...f.source.value,
			source: { association: 'session', revision: 2 },
		});
		expect(() => f.coordinator.confirm(stale, { consent: true })).toThrow();
		expect(() => f.coordinator.setPolicy('manual')).toThrow();
		await f.coordinator.shutdown();
	});
	it('runs stop-only safety and automatic prerequisite recovery without changing intent', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const stale = f.coordinator.review({ kind: 'recheck' });
		f.source.value = captureBundledPlanningSnapshot({
			...f.source.value,
			source: { association: 'session', revision: 1 },
			prerequisites: f.source.value.prerequisites.map((row) => ({
				...row,
				blockers: row.componentId === 'editor' ? ['entry-unavailable'] : [],
			})),
		});
		f.source.listener?.({ owner: null, replaced: false });
		await tick();
		expect(
			f.coordinator.status().planning.instances.every((row) => row.status === 'inactive'),
		).toBe(true);
		expect(() => f.coordinator.confirm(stale, { consent: true })).toThrow();
		f.source.value = captureBundledPlanningSnapshot({
			...f.source.value,
			source: { association: 'session', revision: 2 },
			prerequisites: f.source.value.prerequisites.map((row) => ({ ...row, blockers: [] })),
		});
		f.source.listener?.({ owner: null, replaced: false });
		await tick();
		expect(f.calls).toEqual(['editor', 'toolbar', 'editor', 'toolbar']);
		expect(f.source.writes).toBe(0);
		await f.coordinator.shutdown();
	});
	it('fails closed on catalog replacement even when the source omits replacement notification', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		f.source.value = initial();
		f.source.listener?.({ owner: null, replaced: false });
		expect(f.coordinator.status().planningCurrent).toBe(false);
		expect(f.coordinator.status().unavailable).toBe(true);
		await f.coordinator.shutdown();
	});
	it('retains an admitted action across review cancellation and drains it on shutdown', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		let finish!: () => void;
		const delivered = new Promise<void>((resolve) => {
			finish = resolve;
		});
		const admit = f.source.admit.bind(f.source);
		f.source.admit = (stamp, owner, changes) => {
			const result = admit(stamp, owner, changes);
			return result.accepted
				? { accepted: true, completion: delivered.then(() => result.completion) }
				: result;
		};
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'disabled',
		});
		const action = f.coordinator.confirm(review, { consent: true });
		f.coordinator.cancelReview();
		expect(f.coordinator.status().pending).toBe(true);
		const shutdown = f.coordinator.shutdown();
		expect(f.source.listener).not.toBeNull();
		finish();
		expect((await action).write).toBe('saved-to-memory');
		await shutdown;
		expect(f.source.listener).toBeNull();
		expect(f.coordinator.status().planning.windows).toHaveLength(0);
	});
	it('does not write unchanged choices, bounds subscriptions and retains failed cleanup ownership', async () => {
		const f = fixture();
		f.coordinator.openWindow('workspace', 'Workspace');
		await tick();
		const release = f.coordinator.subscribe(() => {});
		expect(() => f.coordinator.subscribe(() => {})).toThrow();
		release();
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: consumer,
			choice: 'enabled',
		});
		expect((await f.coordinator.confirm(review, { consent: true })).write).toBe('not-needed');
		expect(f.source.writes).toBe(0);
		f.failDispose();
		await expect(f.coordinator.shutdown()).rejects.toThrow('Cleanup failed');
		expect(f.coordinator.status().closed).toBe(true);
		expect(f.coordinator.status().unavailable).toBe(true);
		expect(f.coordinator.status().planning.windows).toHaveLength(1);
		expect(f.source.listener).not.toBeNull();
		expect(() => f.coordinator.openWindow('replacement', 'Replacement')).toThrow();
	});
});
