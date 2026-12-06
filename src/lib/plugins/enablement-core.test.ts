// @vitest-environment node
import { describe, expect, it } from 'vitest';
import { createHost } from '../../../packages-js/plugins/command-component-fixture';
import type { FrontendContext } from '@writers-ide/plugins';
import {
	captureBundledPlanningCatalog,
	captureBundledPlanningSnapshot,
	BundledEnablementPlanner,
	EnablementCoreCoordinator,
	type BundledPlanningSnapshot,
	type PlanningCatalog,
	type EnablementSource,
	type LiveSourceEvent,
	type LiveWriteAdmission,
} from './enablement-core';
import type { EnablementChoiceChange, EnablementInstanceTarget } from './enablement-planner-model';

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
function initial(catalog = captureBundledPlanningCatalog(catalogInput())): BundledPlanningSnapshot {
	return captureBundledPlanningSnapshot({
		complete: true,
		source: { association: 'session', revision: 0 },
		catalog,
		provenance: { kind: 'bundled', catalog },
		projects: [],
		windows: [],
		overrides: [],
		instances: [],
		applications: [provider, consumer].map((identity) => ({ ...identity, choice: 'enabled' })),
		prerequisites: [provider, consumer].map((identity) => ({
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
	read(): BundledPlanningSnapshot {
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
		return { accepted: true, completion: Promise.resolve({ status: 'saved-to-memory' }) };
	}
}
async function tick(): Promise<void> {
	for (let index = 0; index < 12; index++) {
		await Promise.resolve();
	}
}
function fixture(failProvider = false) {
	const source = new TestSource();
	const calls: string[] = [];
	let fail = failProvider;
	let disposeFailure = false;
	const coordinator = new EnablementCoreCoordinator({
		source,
		entries: [provider, consumer].map((identity) => ({
			...identity,
			entry: identity.componentId,
			implementation: {
				activate(context: FrontendContext<unknown>) {
					calls.push(identity.componentId);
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
			const host = createHost({ recordSetup });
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
		recover() {
			fail = false;
		},
		failDispose() {
			disposeFailure = true;
		},
	};
}
function target(
	component: { packageId: string; componentId: string } = consumer,
): EnablementInstanceTarget {
	return { ...component, projectId: null, windowId: 'workspace', openingId: null };
}

describe('bundled source-neutral boundaries', () => {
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

describe('shared bundled execution', () => {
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
