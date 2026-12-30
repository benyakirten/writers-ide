// @vitest-environment node
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { FrontendContext } from '@writers-ide/plugins';
import { createHost } from '../../../../../packages-js/plugins/host/command-component-fixture';
import type { CommandComponentHost } from '../../../../../packages-js/plugins/host/command-component-host';
import { definePluginCommand } from '@writers-ide/plugins';
import { generateManifestRuntimeCatalog } from '../../../../../tooling/manifest-runtime/generate.mjs';
import { EnablementLiveCoordinator, type EnablementLiveSnapshot } from './enablement-live';
import { EnablementLiveSource } from './enablement-live-source';
import { captureEnablementSnapshot } from '../planner/snapshot';
import type { EnablementSnapshot } from '../planner/model';
import type {
	ManifestRuntimeCatalog,
	ManifestRuntimeComponent,
} from '../../manifest/manifest-runtime-catalog';

const caseId = 'live-test-v1';
const identity = (componentId: string) => ({ packageId: '@fixture/live', componentId });
const provider = identity('provider');
const consumer = identity('consumer');
const optional = identity('optional');
const independent = identity('independent');
function input(
	choice: 'enabled' | 'disabled' = 'disabled',
	policy: 'automatic' | 'manual' = 'automatic',
): EnablementSnapshot {
	const components: ManifestRuntimeComponent[] = [provider, consumer, optional, independent].map(
		(id) => ({
			...id,
			displayName: id.componentId,
			description: 'Fixture component',
			scope: id.componentId === 'provider' ? 'application' : 'project',
			entry: 'entry.js',
			styles: [],
			runtimeProfile: 'fixture-v1',
			defaultEnabled: true,
			capabilities: [],
			permissions: [],
			provides: [],
			commands: [],
			dependencies:
				id.componentId === 'consumer' || id.componentId === 'optional'
					? [
							{
								alias: 'provider',
								provider,
								version: null,
								optional: id.componentId === 'optional',
								binding: 'instance',
								apis: [],
								commands: [],
							},
						]
					: [],
		}),
	);
	const catalog: ManifestRuntimeCatalog = {
		schemaVersion: 1,
		caseId,
		supportedProfiles: ['fixture-v1'],
		fingerprints: [{ packageId: provider.packageId, sha256: 'a'.repeat(64) }],
		packages: [
			{
				packageId: provider.packageId,
				version: '1.0.0',
				displayName: 'Live fixture',
				description: 'Synthetic fixture',
			},
		],
		components,
		resolution: {
			components: components.map((component) => ({
				...identity(component.componentId),
				blockers: [],
				dependencies: component.dependencies.map((edge) => ({
					alias: edge.alias,
					binding: 'same-window',
					issues: [],
				})),
			})),
			requiredOrder: [provider, consumer, optional, independent],
			requiredCycles: [],
		},
	};
	const projects = ['a', 'b', 'unopened'].map((id) => ({ id, name: id }));
	const contexts = components.flatMap((component) =>
		(component.scope === 'application' ? [null] : projects.map((project) => project.id)).map(
			(projectId) => ({ ...identity(component.componentId), projectId }),
		),
	);
	return {
		complete: true,
		source: { association: 'live-source', revision: 0 },
		catalog,
		artifacts: [
			{
				packageId: provider.packageId,
				artifactId: 'live-artifact',
				version: '1.0.0',
				fingerprint: 'a'.repeat(64),
			},
		],
		projects,
		windows: [],
		applications: components.map((component) => ({ ...identity(component.componentId), choice })),
		overrides: contexts
			.filter((context) => context.projectId !== null)
			.map((context) => ({ ...context, projectId: context.projectId!, choice: 'inherit' })),
		prerequisites: contexts.map((context) => ({ ...context, blockers: [] })),
		instances: [],
		retryPolicy: policy,
	};
}
const cleanups: (() => Promise<void>)[] = [];
afterEach(async () => {
	for (const cleanup of cleanups.splice(0)) {
		await cleanup();
	}
});
async function tick() {
	for (let index = 0; index < 8; index++) {
		await Promise.resolve();
	}
}
function barrier() {
	let release!: () => void;
	const promise = new Promise<void>((resolve) => {
		release = resolve;
	});
	return { promise, release };
}
function fixture(
	snapshot = input(),
	activate?: (context: FrontendContext<unknown>) => void,
	omittedEntries: readonly string[] = [],
	configureHost?: (host: CommandComponentHost, windowId: string) => (() => void) | void,
) {
	const source = new EnablementLiveSource(snapshot, caseId);
	const hosts = new Map<string, CommandComponentHost>();
	const calls: string[] = [];
	const contexts: FrontendContext<unknown>[] = [];
	const coordinator = new EnablementLiveCoordinator({
		source,
		entries: snapshot.catalog.components
			.filter((component) => !omittedEntries.includes(component.componentId))
			.map((component) => ({
				...identity(component.componentId),
				entry: component.entry,
				implementation: {
					activate(context: FrontendContext<unknown>) {
						calls.push(`${context.identity.componentId}:${context.project?.openingId ?? 'app'}`);
						contexts.push(context);
						activate?.(context);
					},
				},
			})),
		createAssembly({ windowId, recordSetup }) {
			const host = createHost({ recordSetup });
			hosts.set(windowId, host);
			const dispose = configureHost?.(host, windowId) ?? (() => host.dispose());
			return { host, dispose };
		},
	});
	cleanups.push(() => coordinator.shutdown());
	return { source, hosts, calls, contexts, coordinator };
}
async function choose(
	f: ReturnType<typeof fixture>,
	component = consumer,
	choice: 'enabled' | 'disabled' = 'enabled',
) {
	const review = f.coordinator.review({ kind: 'application-choice', component, choice });
	return f.coordinator.confirm(review, { consent: true });
}
function target(f: ReturnType<typeof fixture>, componentId: string, windowId = 'w1') {
	const instance = f.coordinator
		.snapshot()
		.planning.instances.find(
			(row) => row.componentId === componentId && row.windowId === windowId,
		)!;
	const { packageId, projectId, openingId } = instance;
	return { packageId, componentId, projectId, openingId, windowId };
}

describe('lost terminal setup observation', () => {
	it.each([false, true])(
		'returns an explicit stale capture and saved result without fabricating success (latched safety stop: %s)',
		async (stopLatched) => {
			const initial = input();
			const source = new EnablementLiveSource(initial, caseId);
			const calls: string[] = [];
			const contexts: FrontendContext<unknown>[] = [];
			const deliveries: EnablementLiveSnapshot[] = [];
			let host!: CommandComponentHost;
			let lostSlot = '';
			let bridgeCalls = 0;
			const coordinator = new EnablementLiveCoordinator({
				source,
				entries: initial.catalog.components.map((component) => ({
					...identity(component.componentId),
					entry: component.entry,
					implementation: {
						activate(context: FrontendContext<unknown>) {
							calls.push(context.identity.componentId);
							contexts.push(context);
							if (stopLatched && context.identity.componentId === 'provider') {
								source.setPrerequisites({ ...independent, projectId: 'a' }, ['permission']);
							}
						},
					},
				})),
				createAssembly({ recordSetup }) {
					host = createHost({
						recordSetup(observation) {
							if (observation.phase === 'succeeded' && observation.slotId === lostSlot) {
								throw new Error('terminal record lost before forwarding');
							}
							recordSetup(observation);
						},
					});
					return {
						host,
						dispose() {
							bridgeCalls++;
							host.dispose();
						},
					};
				},
			});
			cleanups.push(() => coordinator.shutdown());
			coordinator.subscribe((status) => deliveries.push(status));
			coordinator.openWindow('w1', 'First');
			lostSlot = host.list()[0].slotId;
			coordinator.openProject('w1', 'a');
			await tick();
			expect(coordinator.snapshot().planningCurrent).toBe(true);
			let independentActivation: string | undefined;
			if (stopLatched) {
				const enableIndependent = coordinator.review({
					kind: 'application-choice',
					component: independent,
					choice: 'enabled',
				});
				await coordinator.confirm(enableIndependent, { consent: true });
				independentActivation = contexts.find(
					(context) => context.identity.componentId === 'independent',
				)!.identity.activationId;
			}
			const review = coordinator.review({
				kind: 'application-choice',
				component: consumer,
				choice: 'enabled',
			});
			const result = await coordinator.confirm(review, { consent: true });
			expect(result.write).toBe('saved-to-memory');
			expect(result.instances.find((row) => row.componentId === 'provider')!.outcome).toBe(
				'unfinished',
			);
			expect(result.instances.find((row) => row.componentId === 'consumer')!.outcome).toBe(
				'unfinished',
			);
			expect(calls.filter((call) => call === 'provider')).toHaveLength(1);
			expect(calls).not.toContain('consumer');
			const active = host.get(lostSlot)!;
			expect(active.status).toBe('active');
			expect(active.instanceId).toBeDefined();
			expect(host.setupObservationHealthy).toBe(false);
			const providerContext = contexts.find(
				(context) => context.identity.componentId === 'provider',
			)!;
			expect(providerContext.signal.aborted).toBe(false);
			expect(source.read().applications.find((row) => row.componentId === 'provider')!.choice).toBe(
				'enabled',
			);
			expect(source.read().applications.find((row) => row.componentId === 'consumer')!.choice).toBe(
				'enabled',
			);
			const status = coordinator.snapshot();
			expect(status.pending).toBe(false);
			expect(status.unavailable).toBe(true);
			expect(status.planningCurrent).toBe(false);
			expect(status.result).toBe(result);
			const cachedProvider = status.planning.instances.find(
				(row) => row.componentId === 'provider',
			)!;
			expect(cachedProvider.status).toBe('inactive');
			expect(cachedProvider.history.setup).toBe('not-run');
			expect(cachedProvider.activationId).toBeNull();
			expect(() => captureEnablementSnapshot(status.planning, caseId)).not.toThrow();
			const invalidInstances = status.planning.instances.map((instance) =>
				instance.componentId === 'provider'
					? { ...instance, status: 'active', activationId: active.instanceId }
					: instance,
			);
			expect(() =>
				captureEnablementSnapshot({ ...status.planning, instances: invalidInstances }, caseId),
			).toThrow('active observation requires successful setup');
			expect(coordinator.snapshot().planning).toBe(status.planning);
			expect(() => coordinator.review({ kind: 'recheck' })).toThrow('Unavailable');
			expect(() => coordinator.setPolicy('automatic')).toThrow('Unavailable');
			coordinator.recheck();
			await tick();
			expect(calls.filter((call) => call === 'provider')).toHaveLength(1);
			expect(calls).not.toContain('consumer');
			expect(deliveries.at(-1)!.planningCurrent).toBe(false);
			const delivered = deliveries.length;
			await tick();
			expect(deliveries).toHaveLength(delivered);
			if (stopLatched) {
				const independentContext = contexts.find(
					(context) => context.identity.componentId === 'independent',
				)!;
				expect(independentContext.signal.aborted).toBe(true);
				expect(host.list().some((row) => row.instanceId === independentActivation)).toBe(false);
			}
			await expect(coordinator.shutdown()).resolves.toBeUndefined();
			await expect(coordinator.shutdown()).resolves.toBeUndefined();
			expect(bridgeCalls).toBe(1);
			expect(providerContext.signal.aborted).toBe(true);
			const closed = coordinator.snapshot();
			expect(closed.closed).toBe(true);
			expect(closed.planningCurrent).toBe(true);
			expect(closed.planning.instances).toHaveLength(0);
		},
	);
	it('keeps healthy planning captures current across ordinary writes and closure', async () => {
		const f = fixture();
		expect(f.coordinator.snapshot().planningCurrent).toBe(true);
		f.coordinator.openWindow('w1', 'First');
		f.coordinator.openProject('w1', 'a');
		await tick();
		expect(f.coordinator.snapshot().planningCurrent).toBe(true);
		await choose(f);
		expect(f.coordinator.snapshot().planningCurrent).toBe(true);
		f.coordinator.closeWindow('w1');
		expect(f.coordinator.snapshot().planningCurrent).toBe(true);
	});
});

describe('remaining lifecycle review regressions', () => {
	it.each(['before-close', 'after-close'] as const)(
		'retains failed opening A cleanup across successful B cleanup when A fails %s',
		async (phase) => {
			const f = fixture(input('enabled'));
			f.coordinator.openWindow('w1', 'First');
			const first = f.coordinator.openProject('w1', 'a');
			const second = f.coordinator.openProject('w1', 'b');
			await tick();
			const host = f.hosts.get('w1')!;
			const close = host.closeProject.bind(host);
			let fail = true;
			vi.spyOn(host, 'closeProject').mockImplementation((reference) => {
				if (reference === first && fail) {
					fail = false;
					if (phase === 'after-close') {
						close(reference);
					}
					throw new Error('A closure failed');
				}
				close(reference);
			});
			expect(() => f.coordinator.closeProject('w1', first.openingId)).toThrow('A closure failed');
			expect(host.projectReference(first.openingId)).toBe(
				phase === 'after-close' ? undefined : first,
			);
			expect(f.coordinator.snapshot().planning.windows[0].openings).toHaveLength(2);
			f.coordinator.closeProject('w1', second.openingId);
			const retained = f.coordinator.snapshot();
			expect(retained.unavailable).toBe(true);
			expect(retained.planning.windows[0].openings).toEqual([
				{ id: first.openingId, projectId: first.id },
			]);
			expect(
				retained.planning.instances.filter((row) => row.openingId === first.openingId),
			).toHaveLength(3);
			expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow('Unavailable');
			expect(() => f.coordinator.openProject('w1', 'unopened')).toThrow('Unavailable');
			expect(() => f.coordinator.setPolicy('manual')).toThrow('Unavailable');
			f.coordinator.recheck();
			await tick();
			expect(f.coordinator.snapshot().unavailable).toBe(true);
			expect(f.source.read().source.revision).toBe(0);
			f.coordinator.closeProject('w1', first.openingId);
			expect(host.projectReference(first.openingId)).toBeUndefined();
			expect(f.coordinator.snapshot().planning.windows[0].openings).toHaveLength(0);
			expect(f.coordinator.snapshot().unavailable).toBe(false);
			const replacement = f.coordinator.openProject('w1', 'a');
			expect(replacement.openingId).not.toBe(first.openingId);
		},
	);
	it.each(['close-window', 'shutdown'] as const)(
		'runs bridge disposal exactly once when plugin cleanup reenters %s',
		async (operation) => {
			let bridgeCalls = 0;
			let cleanupCalls = 0;
			const f = fixture(
				input('enabled'),
				(context) => {
					if (context.identity.componentId === 'consumer') {
						context.own(() => {
							cleanupCalls++;
							f.coordinator.closeWindow('w1');
						});
					}
				},
				[],
				(host) => () => {
					bridgeCalls++;
					if (bridgeCalls > 1) {
						throw new Error('duplicate bridge disposal');
					}
					host.dispose();
				},
			);
			f.coordinator.openWindow('w1', 'First');
			f.coordinator.openProject('w1', 'a');
			await tick();
			expect(f.calls.some((call) => call.startsWith('consumer:'))).toBe(true);
			if (operation === 'shutdown') {
				await expect(f.coordinator.shutdown()).resolves.toBeUndefined();
			} else {
				expect(() => f.coordinator.closeWindow('w1')).not.toThrow();
			}
			expect(cleanupCalls).toBe(1);
			expect(bridgeCalls).toBe(1);
			const snapshot = f.coordinator.snapshot();
			expect(snapshot.planning.windows).toHaveLength(0);
			expect(snapshot.planning.instances).toHaveLength(0);
			expect(snapshot.unavailable).toBe(false);
			await expect(f.coordinator.shutdown()).resolves.toBeUndefined();
			expect(bridgeCalls).toBe(1);
		},
	);
	it('retains failed reentrant disposal until an explicit retry rather than releasing capacity', async () => {
		let bridgeCalls = 0;
		const f = fixture(
			input('enabled'),
			(context) => {
				if (context.identity.componentId === 'consumer') {
					context.own(() => f.coordinator.closeWindow('w1'));
				}
			},
			[],
			(host) => () => {
				bridgeCalls++;
				if (bridgeCalls === 1) {
					throw new Error('first disposal failed');
				}
				host.dispose();
			},
		);
		f.coordinator.openWindow('w1', 'First');
		f.coordinator.openProject('w1', 'a');
		await tick();
		expect(() => f.coordinator.closeWindow('w1')).toThrow('first disposal failed');
		expect(bridgeCalls).toBe(1);
		expect(f.coordinator.snapshot().planning.windows).toHaveLength(1);
		expect(f.coordinator.snapshot().unavailable).toBe(true);
		expect(() => f.coordinator.openWindow('w2', 'Second')).toThrow('Unavailable');
		f.coordinator.closeWindow('w1');
		expect(bridgeCalls).toBe(2);
		expect(f.coordinator.snapshot().planning.windows).toHaveLength(0);
		await f.coordinator.shutdown();
		expect(bridgeCalls).toBe(2);
	});
});

describe('independent review regressions', () => {
	it('retains a failed application owner and capacity when registration rollback fails', async () => {
		const initial = input();
		const components = initial.catalog.components.map((component) =>
			component.componentId === 'independent'
				? { ...component, scope: 'application' as const }
				: component,
		);
		const snapshot = {
			...initial,
			catalog: { ...initial.catalog, components },
			overrides: initial.overrides.filter((row) => row.componentId !== 'independent'),
			prerequisites: [
				...initial.prerequisites.filter((row) => row.componentId !== 'independent'),
				{ ...independent, projectId: null, blockers: [] },
			],
		};
		const f = fixture(snapshot, undefined, [], (host, windowId) => {
			if (windowId !== 'w1') {
				return;
			}
			const register = host.register.bind(host);
			vi.spyOn(host, 'register')
				.mockImplementationOnce(register)
				.mockImplementationOnce(() => {
					throw new Error('registration failed');
				});
			vi.spyOn(host, 'unregister').mockImplementationOnce(() => {
				throw new Error('rollback failed');
			});
		});
		expect(() => f.coordinator.openWindow('w1', 'First')).toThrow('registration failed');
		expect(f.hosts.get('w1')!.list()).toHaveLength(1);
		const failed = f.coordinator.snapshot();
		expect(failed.planning.windows).toHaveLength(1);
		expect(failed.planning.instances).toHaveLength(2);
		expect(failed.unavailable).toBe(true);
		expect(() => f.coordinator.openWindow('w2', 'Second')).toThrow('Unavailable');
		expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow('Unavailable');
		f.coordinator.recheck();
		await tick();
		expect(f.source.read().source.revision).toBe(0);
		f.coordinator.closeWindow('w1');
		expect(f.hosts.get('w1')!.list()).toHaveLength(0);
		expect(f.coordinator.snapshot().planning.windows).toHaveLength(0);
		f.coordinator.openWindow('w2', 'Second');
		await tick();
		expect(f.coordinator.snapshot().unavailable).toBe(false);
	});
	it('restarts all admitted dependents after a saved provider enable without broadening starts', async () => {
		const f = fixture(input('enabled'));
		f.coordinator.openWindow('w1', 'First');
		f.coordinator.openProject('w1', 'a');
		await tick();
		await choose(f, provider, 'disabled');
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: provider,
			choice: 'enabled',
		});
		expect(review.starts.map((row) => row.componentId)).toEqual(['provider', 'consumer']);
		const before = f.calls.length;
		const result = await f.coordinator.confirm(review, { consent: true });
		expect(result.write).toBe('saved-to-memory');
		expect(
			result.instances.filter((row) => row.outcome === 'started').map((row) => row.componentId),
		).toEqual(expect.arrayContaining(['provider', 'consumer']));
		expect(f.calls.slice(before).map((call) => call.split(':')[0])).toEqual([
			'provider',
			'consumer',
		]);
		expect(
			f.coordinator.snapshot().planning.instances.find((row) => row.componentId === 'consumer')!
				.status,
		).toBe('active');
	});
	it.each(['unregister', 'bridge'] as const)(
		'keeps a retained disposing owner unavailable after %s failure until cleanup succeeds',
		async (failure) => {
			let fail = false;
			const f = fixture(input(), undefined, [], (host, windowId) => {
				if (windowId !== 'w1') {
					return;
				}
				const unregister = host.unregister.bind(host);
				vi.spyOn(host, 'unregister').mockImplementation((slotId, options) => {
					if (fail && failure === 'unregister' && slotId === 'live-0') {
						fail = false;
						throw new Error('application unregister failed');
					}
					return unregister(slotId, options);
				});
				return () => {
					if (fail && failure === 'bridge') {
						fail = false;
						throw new Error('bridge disposal failed');
					}
					host.dispose();
				};
			});
			f.coordinator.openWindow('w1', 'First');
			f.coordinator.openProject('w1', 'a');
			await tick();
			fail = true;
			expect(() => f.coordinator.closeWindow('w1')).toThrow(
				failure === 'bridge' ? 'bridge disposal failed' : 'application unregister failed',
			);
			expect(f.coordinator.snapshot().planning.windows[0].openings).toHaveLength(0);
			expect(f.coordinator.snapshot().unavailable).toBe(true);
			expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow('Unavailable');
			expect(() => f.coordinator.setPolicy('manual')).toThrow('Unavailable');
			f.coordinator.recheck();
			await tick();
			expect(f.coordinator.snapshot().unavailable).toBe(true);
			f.coordinator.closeWindow('w1');
			f.coordinator.openWindow('w2', 'Second');
			await tick();
			expect(f.coordinator.snapshot().unavailable).toBe(false);
		},
	);
	it('drains a saved write without starting into an owner whose delayed teardown failed', async () => {
		let fail = true;
		const f = fixture(input(), undefined, [], (host) => () => {
			if (fail) {
				fail = false;
				throw new Error('bridge disposal failed');
			}
			host.dispose();
		});
		f.coordinator.openWindow('w1', 'First');
		const project = f.coordinator.openProject('w1', 'a');
		await tick();
		const delivery = barrier();
		f.source.nextWrite({ delivery: delivery.promise });
		const completion = choose(f);
		expect(() => f.coordinator.closeWindow('w1')).toThrow('bridge disposal failed');
		delivery.release();
		const result = await completion;
		expect(result.write).toBe('saved-to-memory');
		expect(f.source.read().source.revision).toBe(1);
		expect(f.calls).toHaveLength(0);
		expect(
			result.instances
				.filter((row) => row.openingId === project.openingId)
				.every((row) => row.outcome === 'departed'),
		).toBe(true);
		expect(result.instances.find((row) => row.componentId === 'provider')!.outcome).toBe(
			'unfinished',
		);
		expect(f.coordinator.snapshot().unavailable).toBe(true);
		f.coordinator.closeWindow('w1');
	});
	it('fails closed when status observation throws, preserving saved intent and suppressing later setup', async () => {
		const f = fixture();
		f.coordinator.openWindow('w1', 'First');
		const project = f.coordinator.openProject('w1', 'a');
		await tick();
		const host = f.hosts.get('w1')!;
		const observation = vi.spyOn(host, 'list').mockImplementationOnce(() => {
			throw new Error('raw observer failure must not be retained');
		});
		const result = await choose(f);
		expect(result.write).toBe('saved-to-memory');
		expect(f.source.read().source.revision).toBe(1);
		expect(f.calls.map((call) => call.split(':')[0])).toEqual(['provider']);
		expect(observation.mock.results[0].type).toBe('throw');
		expect(f.coordinator.snapshot().unavailable).toBe(true);
		expect(JSON.stringify(f.coordinator.snapshot())).not.toContain('raw observer failure');
		expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow('Unavailable');
		f.coordinator.closeProject('w1', project.openingId);
		f.coordinator.recheck();
		await tick();
		expect(f.coordinator.snapshot().unavailable).toBe(true);
		f.coordinator.closeWindow('w1');
		expect(f.coordinator.snapshot().unavailable).toBe(false);
	});
	it('reports every departed exact-opening target after callback-deferred closure', async () => {
		let openingId = '';
		const f = fixture(input(), (context) => {
			if (context.identity.componentId === 'consumer') {
				f.coordinator.closeProject('w1', openingId);
			}
		});
		f.coordinator.openWindow('w1', 'First');
		openingId = f.coordinator.openProject('w1', 'a').openingId;
		await tick();
		const result = await choose(f);
		const departed = result.instances.filter((row) => row.openingId === openingId);
		expect(departed).toHaveLength(3);
		expect(departed.every((row) => row.outcome === 'departed')).toBe(true);
		expect(result.instances.find((row) => row.componentId === 'provider')!.outcome).toBe('started');
		expect(f.coordinator.snapshot().planning.windows[0].openings).toHaveLength(0);
		const replacement = f.coordinator.openProject('w1', 'a');
		expect(replacement.openingId).not.toBe(openingId);
		expect(result.instances.some((row) => row.openingId === replacement.openingId)).toBe(false);
	});
	it('captures the original activate function and invokes it with its original implementation receiver', async () => {
		const source = new EnablementLiveSource(input(), caseId);
		const receivers: unknown[] = [];
		const markers: string[] = [];
		const implementation = {
			marker: 'original receiver',
			activate(_context: FrontendContext<unknown>) {
				receivers.push(this);
				markers.push(this.marker);
			},
		};
		const coordinator = new EnablementLiveCoordinator({
			source,
			entries: [{ ...provider, entry: 'entry.js', implementation }],
			createAssembly({ recordSetup }) {
				const host = createHost({ recordSetup });
				return { host, dispose: () => host.dispose() };
			},
		});
		cleanups.push(() => coordinator.shutdown());
		implementation.activate = () => {
			throw new Error('replacement must not execute');
		};
		coordinator.openWindow('w1', 'First');
		await tick();
		const review = coordinator.review({
			kind: 'application-choice',
			component: provider,
			choice: 'enabled',
		});
		const result = await coordinator.confirm(review, { consent: true });
		expect(result.instances.find((row) => row.componentId === 'provider')!.outcome).toBe('started');
		expect(receivers).toEqual([implementation]);
		expect(markers).toEqual(['original receiver']);
	});
});

describe('private live enablement', () => {
	it('registers disabled definitions and preserves healthy activations, optional consumers and exact openings', async () => {
		const f = fixture();
		f.coordinator.openWindow('w1', 'First');
		const first = f.coordinator.openProject('w1', 'a');
		const second = f.coordinator.openProject('w1', 'b');
		await tick();
		expect(f.hosts.get('w1')!.list()).toHaveLength(7);
		expect(f.calls).toHaveLength(0);
		await choose(f, optional);
		await choose(f, independent);
		const before = f.coordinator
			.snapshot()
			.planning.instances.filter((row) => row.status === 'active');
		await choose(f);
		const providerId = f.coordinator
			.snapshot()
			.planning.instances.find((row) => row.componentId === 'provider')!.activationId;
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		expect(review.requiresConsent).toBe(true);
		expect(() => f.coordinator.confirm(review, { consent: false })).toThrow('Consent');
		await f.coordinator.confirm(review, { consent: true });
		for (const instance of before) {
			expect(
				f.coordinator
					.snapshot()
					.planning.instances.find((row) => row.activationId === instance.activationId),
			).toBeDefined();
		}
		await choose(f, provider);
		expect(
			f.coordinator.snapshot().planning.instances.find((row) => row.componentId === 'provider')!
				.activationId,
		).not.toBe(providerId);
		f.coordinator.selectProject('w1', second.openingId);
		expect(target(f, 'consumer').openingId).toBe(first.openingId);
	});
	it('attempts a failed provider once and records no consumer setup failure; Retry is exact-window scoped', async () => {
		let fail = true;
		const f = fixture(input(), (context) => {
			if (context.identity.componentId === 'provider' && fail) {
				throw new Error('own setup');
			}
		});
		f.coordinator.openWindow('w1', 'First');
		f.coordinator.openProject('w1', 'a');
		f.coordinator.openWindow('w2', 'Second');
		f.coordinator.openProject('w2', 'a');
		await tick();
		const result = await choose(f);
		expect(result.write).toBe('saved-to-memory');
		expect(f.calls.filter((call) => call.startsWith('provider'))).toHaveLength(2);
		expect(f.calls.filter((call) => call.startsWith('consumer'))).toHaveLength(0);
		expect(
			f.coordinator
				.snapshot()
				.planning.instances.filter((row) => row.componentId === 'consumer')
				.every((row) => row.history.setup === 'not-run'),
		).toBe(true);
		f.coordinator.recheck();
		await tick();
		expect(f.calls).toHaveLength(2);
		await choose(f, provider, 'disabled');
		await choose(f, provider);
		expect(f.calls).toHaveLength(2);
		fail = false;
		const review = f.coordinator.review({ kind: 'retry', instance: target(f, 'consumer') });
		const retry = await f.coordinator.confirm(review, { consent: true });
		expect(retry.write).toBe('not-needed');
		expect(
			f.coordinator
				.snapshot()
				.planning.instances.find((row) => row.componentId === 'provider' && row.windowId === 'w2')!
				.status,
		).toBe('failed');
		expect(
			f.coordinator
				.snapshot()
				.planning.instances.find((row) => row.componentId === 'consumer' && row.windowId === 'w1')!
				.status,
		).toBe('active');
	});
	it('rejects copied, foreign, replaced, retired and ABA-stale reviews', async () => {
		const f = fixture();
		f.coordinator.openWindow('w1', 'First');
		await tick();
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: provider,
			choice: 'enabled',
		});
		expect(() => f.coordinator.confirm({ ...review }, { consent: true })).toThrow('Foreign');
		f.source.setPrerequisites({ ...provider, projectId: null }, ['permission']);
		f.source.setPrerequisites({ ...provider, projectId: null }, []);
		expect(() => f.coordinator.confirm(review, { consent: true })).toThrow('Review required');
		const next = f.coordinator.review(review.request);
		f.coordinator.review(review.request);
		expect(() => f.coordinator.confirm(next, { consent: true })).toThrow('Foreign');
		f.source.replace();
		expect(() => f.coordinator.review(review.request)).toThrow('Unavailable');
	});
	it('uses last confirmed intent for safety during independent execution and delivery barriers', async () => {
		const f = fixture(input('enabled', 'manual'));
		f.coordinator.openWindow('w1', 'First');
		f.coordinator.openProject('w1', 'a');
		await tick();
		expect(
			f.coordinator.snapshot().planning.instances.filter((row) => row.status === 'active'),
		).toHaveLength(4);
		const delivery = barrier();
		f.source.nextWrite({ delivery: delivery.promise });
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: provider,
			choice: 'disabled',
		});
		const completion = f.coordinator.confirm(review, { consent: true });
		await tick();
		expect(f.source.read().applications.find((row) => row.componentId === 'provider')!.choice).toBe(
			'disabled',
		);
		expect(
			f.coordinator.snapshot().planning.instances.find((row) => row.componentId === 'provider')!
				.status,
		).toBe('active');
		expect(() => f.coordinator.openWindow('w2', 'Busy')).toThrow('Busy');
		expect(() => f.coordinator.setPolicy('automatic')).toThrow('Busy');
		f.source.setPrerequisites({ ...provider, projectId: null }, ['permission']);
		f.source.setPrerequisites({ ...provider, projectId: null }, []);
		await tick();
		expect(
			f.coordinator.snapshot().planning.instances.find((row) => row.componentId === 'provider')!
				.status,
		).toBe('inactive');
		expect(
			f.coordinator.snapshot().planning.instances.find((row) => row.componentId === 'optional')!
				.status,
		).toBe('active');
		delivery.release();
		await completion;
		await tick();
		expect(
			f.coordinator.snapshot().planning.instances.find((row) => row.componentId === 'provider')!
				.history.blocked,
		).toBe(true);
	});
	it('owns delayed writes through close and shutdown; conflicts do not replay or target reopenings', async () => {
		const f = fixture();
		f.coordinator.openWindow('w1', 'First');
		const opening = f.coordinator.openProject('w1', 'a');
		await tick();
		const execution = barrier();
		f.source.nextWrite({ execution: execution.promise });
		const completion = choose(f);
		f.coordinator.closeProject('w1', opening.openingId);
		expect(() => f.coordinator.openProject('w1', 'a')).toThrow('Busy');
		let drained = false;
		const shutdown = f.coordinator.shutdown().then(() => {
			drained = true;
		});
		await tick();
		expect(drained).toBe(false);
		execution.release();
		expect((await completion).write).toBe('saved-to-memory');
		await shutdown;
		expect(drained).toBe(true);
		expect(f.calls).toHaveLength(0);
	});
	it.each(['conflict', 'rolled-back', 'unknown'] as const)(
		'keeps %s separate from runtime and never replays',
		async (outcome) => {
			const f = fixture();
			f.coordinator.openWindow('w1', 'First');
			await tick();
			f.source.nextWrite({ outcome });
			const result = await choose(f, provider);
			expect(result.write).toBe(outcome);
			expect(f.calls).toHaveLength(0);
			expect(f.source.read().applications[0].choice).toBe('disabled');
			if (outcome === 'unknown') {
				expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow('Unavailable');
			}
		},
	);
	it('retains manual blockage history across ABA until explicit exact-instance Retry', async () => {
		const f = fixture(input('enabled', 'manual'));
		f.coordinator.openWindow('w1', 'First');
		f.coordinator.openProject('w1', 'a');
		await tick();
		f.source.setPrerequisites({ ...consumer, projectId: 'a' }, ['scope-review']);
		f.source.setPrerequisites({ ...consumer, projectId: 'a' }, []);
		await tick();
		expect(
			f.coordinator.snapshot().planning.instances.find((row) => row.componentId === 'consumer')!
				.status,
		).toBe('inactive');
		const review = f.coordinator.review({ kind: 'retry', instance: target(f, 'consumer') });
		await f.coordinator.confirm(review, { consent: true });
		expect(
			f.coordinator.snapshot().planning.instances.find((row) => row.componentId === 'consumer')!
				.status,
		).toBe('active');
	});
	it('bounds panel subscriptions and isolates failed delivery without repeating setup', async () => {
		const f = fixture(input('enabled'));
		const listener = vi.fn();
		const unsubscribe = f.coordinator.subscribe(listener);
		expect(() => f.coordinator.subscribe(listener)).toThrow('capacity');
		f.coordinator.openWindow('w1', 'First');
		await tick();
		expect(f.calls).toHaveLength(1);
		expect(listener.mock.calls.length).toBeLessThan(6);
		unsubscribe();
		expect(() =>
			f.coordinator.subscribe(() => {
				throw new Error('panel gone');
			}),
		).toThrow('delivery');
		f.coordinator.recheck();
		await tick();
		expect(f.calls).toHaveLength(1);
	});
});

describe('live gates, lifecycle races and bounded ownership', () => {
	it('observes real required command loss without inventing consumer setup failure', async () => {
		const initial = input('enabled', 'manual');
		const declaration = { id: 'read', contractId: 'fixture/read', major: 1 };
		const schema = {
			'~standard': {
				version: 1 as const,
				vendor: 'live-test',
				validate: (value: unknown) => ({ value }),
			},
		};
		const contract = definePluginCommand({
			id: declaration.contractId,
			major: 1,
			args: schema,
			result: schema,
		});
		const components = initial.catalog.components.map((component) =>
			component.componentId === 'provider'
				? {
						...component,
						commands: [declaration],
						capabilities: ['contributions.command' as const],
					}
				: component.componentId === 'consumer'
					? {
							...component,
							dependencies: component.dependencies.map((edge) => ({
								...edge,
								commands: [{ ...declaration, alias: 'read' }],
							})),
						}
					: component,
		);
		const snapshot = { ...initial, catalog: { ...initial.catalog, components } };
		let withdraw!: () => void;
		const f = fixture(snapshot, (context) => {
			if (context.identity.componentId === 'provider') {
				withdraw = context.contributions.command({
					id: declaration.id,
					name: 'Read',
					contract,
					execute: (value) => value,
				});
			}
		});
		f.coordinator.openWindow('w1', 'First');
		f.coordinator.openProject('w1', 'a');
		await tick();
		const activation = target(f, 'provider');
		const before = f.coordinator
			.snapshot()
			.planning.instances.find((row) => row.componentId === 'provider')!.activationId;
		withdraw();
		await tick();
		const review = f.coordinator.review({ kind: 'retry', instance: target(f, 'consumer') });
		expect(
			review.instances
				.find((row) => row.componentId === 'consumer')!
				.blockers.some((blocker) => blocker.code === 'required-publication'),
		).toBe(true);
		await f.coordinator.confirm(review, { consent: true });
		expect(f.calls.filter((call) => call.startsWith('provider'))).toHaveLength(1);
		expect(
			f.coordinator.snapshot().planning.instances.find((row) => row.componentId === 'provider')!
				.activationId,
		).toBe(before);
		expect(
			f.coordinator.snapshot().planning.instances.find((row) => row.componentId === 'consumer')!
				.history.setup,
		).toBe('succeeded');
		await choose(f, provider, 'disabled');
		await choose(f, provider);
		expect(
			f.coordinator.snapshot().planning.instances.find((row) => row.componentId === 'provider')!
				.activationId,
		).not.toBe(before);
		expect(target(f, 'provider')).toEqual(activation);
	});
	it('never registers native/style blocked providers or starts their required consumers', async () => {
		const initial = input('enabled');
		const components = initial.catalog.components.map((component) =>
			component.componentId === 'provider'
				? {
						...component,
						permissions: [{ operation: 'external.open' as const, resource: 'http-https' as const }],
					}
				: component.componentId === 'independent'
					? { ...component, styles: ['style.css'] }
					: component,
		);
		const f = fixture({ ...initial, catalog: { ...initial.catalog, components } });
		f.coordinator.openWindow('w1', 'First');
		f.coordinator.openProject('w1', 'a');
		await tick();
		expect(f.hosts.get('w1')!.list()).toHaveLength(2);
		expect(
			f.calls.some(
				(call) =>
					call.startsWith('provider') ||
					call.startsWith('consumer') ||
					call.startsWith('independent'),
			),
		).toBe(false);
		expect(f.calls.some((call) => call.startsWith('optional'))).toBe(true);
	});
	it('rejects callback reentry and defers exact-opening closure until setup returns', async () => {
		const violations: string[] = [];
		let openingId = '';
		const f = fixture(input(), (context) => {
			if (context.identity.componentId !== 'consumer') {
				return;
			}
			try {
				f.coordinator.review({ kind: 'recheck' });
			} catch {
				violations.push('busy');
			}
			f.coordinator.closeProject('w1', openingId);
		});
		f.coordinator.openWindow('w1', 'First');
		openingId = f.coordinator.openProject('w1', 'a').openingId;
		await tick();
		await choose(f);
		expect(violations).toEqual(['busy']);
		expect(f.coordinator.snapshot().planning.windows[0].openings).toHaveLength(0);
		const replacement = f.coordinator.openProject('w1', 'a');
		expect(replacement.openingId).not.toBe(openingId);
	});
	it('preserves selected-project-independent review freshness and invalidates close/reopen ABA', async () => {
		const f = fixture();
		f.coordinator.openWindow('w1', 'First');
		const first = f.coordinator.openProject('w1', 'a');
		const second = f.coordinator.openProject('w1', 'b');
		await tick();
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: independent,
			choice: 'enabled',
		});
		f.coordinator.selectProject('w1', second.openingId);
		await f.coordinator.confirm(review, { consent: true });
		const stale = f.coordinator.review({ kind: 'recheck' });
		f.coordinator.closeProject('w1', first.openingId);
		f.coordinator.openProject('w1', 'a');
		expect(() => f.coordinator.confirm(stale, { consent: true })).toThrow('Review required');
	});
	it('saves no-op requests once and does not overwrite the explicit result with rechecks', async () => {
		const f = fixture();
		f.coordinator.openWindow('w1', 'First');
		await tick();
		await choose(f, provider);
		const stamp = f.source.read().source.revision;
		const result = await choose(f, provider);
		expect(f.source.read().source.revision).toBe(stamp + 1);
		expect(f.calls).toHaveLength(1);
		f.coordinator.recheck();
		await tick();
		expect(f.coordinator.snapshot().result).toBe(result);
	});
	it('keeps full registration choices, including unopened inheritors and explicit overrides', async () => {
		const f = fixture();
		f.coordinator.openWindow('w1', 'First');
		f.coordinator.openProject('w1', 'a');
		await tick();
		const override = f.coordinator.review({
			kind: 'project-choice',
			component: independent,
			projectId: 'b',
			choice: 'disabled',
		});
		await f.coordinator.confirm(override, { consent: true });
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: independent,
			choice: 'enabled',
		});
		expect(
			review.contexts.find(
				(row) => row.componentId === 'independent' && row.projectId === 'unopened',
			)!.effective,
		).toBe('enabled');
		expect(
			review.contexts.find((row) => row.componentId === 'independent' && row.projectId === 'b')!
				.effective,
		).toBe('disabled');
		await f.coordinator.confirm(review, { consent: true });
		f.coordinator.openProject('w1', 'b');
		await tick();
		expect(
			f.coordinator
				.snapshot()
				.planning.instances.find(
					(row) => row.componentId === 'independent' && row.projectId === 'b',
				)!.status,
		).toBe('inactive');
	});
	it('bounds windows and openings without freeing failed cleanup ownership', async () => {
		const f = fixture();
		f.coordinator.openWindow('w1', 'First');
		f.coordinator.openWindow('w2', 'Second');
		expect(() => f.coordinator.openWindow('w3', 'Third')).toThrow('capacity');
		const first = f.coordinator.openProject('w1', 'a');
		f.coordinator.openProject('w1', 'b');
		expect(() => f.coordinator.openProject('w1', 'unopened')).toThrow('capacity');
		const host = f.hosts.get('w1')!;
		const unregister = vi.spyOn(host, 'unregister').mockImplementationOnce(() => {
			throw new Error('fixture rollback');
		});
		expect(() => f.coordinator.closeProject('w1', first.openingId)).toThrow('rollback');
		expect(
			f.coordinator.snapshot().planning.windows.find((row) => row.id === 'w1')!.openings,
		).toHaveLength(2);
		f.coordinator.recheck();
		await tick();
		expect(f.coordinator.snapshot().unavailable).toBe(true);
		expect(() => f.coordinator.review({ kind: 'recheck' })).toThrow('Unavailable');
		unregister.mockRestore();
		f.coordinator.closeProject('w1', first.openingId);
		f.coordinator.openProject('w1', 'unopened');
		expect(f.coordinator.snapshot().unavailable).toBe(false);
	});
});

describe('complete bounds and hard admission', () => {
	it('admits exactly 32 reserved instances and retains at most 32 result rows', async () => {
		const initial = input();
		const components: ManifestRuntimeComponent[] = Array.from({ length: 8 }, (_, index) => ({
			...initial.catalog.components[0],
			...identity(`component-${index}`),
			scope: 'project',
			dependencies: [],
		}));
		const projects = ['a', 'b', 'c', 'd'].map((id) => ({ id, name: id }));
		const contexts = components.flatMap((component) =>
			projects.map((project) => ({ ...identity(component.componentId), projectId: project.id })),
		);
		const catalog = {
			...initial.catalog,
			components,
			resolution: {
				components: components.map((component) => ({
					...identity(component.componentId),
					blockers: [],
					dependencies: [],
				})),
				requiredOrder: components.map((component) => identity(component.componentId)),
				requiredCycles: [],
			},
		};
		const snapshot: EnablementSnapshot = {
			...initial,
			catalog,
			projects,
			applications: components.map((component) => ({
				...identity(component.componentId),
				choice: 'disabled',
			})),
			overrides: contexts.map((context) => ({ ...context, choice: 'inherit' })),
			prerequisites: contexts.map((context) => ({ ...context, blockers: [] })),
		};
		const f = fixture(snapshot);
		for (const id of ['w1', 'w2']) {
			f.coordinator.openWindow(id, id);
			f.coordinator.openProject(id, 'a');
			f.coordinator.openProject(id, 'b');
		}
		await tick();
		expect(f.coordinator.snapshot().planning.instances).toHaveLength(32);
		const result = await choose(f, identity('component-0'), 'disabled');
		expect(result.instances).toHaveLength(32);
		expect(f.source.read().applications.length + f.source.read().overrides.length).toBe(40);
		expect(
			() =>
				new EnablementLiveSource(
					{ ...snapshot, projects: [...projects, { id: 'excess', name: 'Excess' }] },
					caseId,
				),
		).toThrow();
	});
	it('keeps static incompatibility and missing trusted bindings unregistered', async () => {
		const initial = input('enabled');
		const components = initial.catalog.components.map((component) =>
			component.componentId === 'optional'
				? { ...component, runtimeProfile: 'unsupported-v1' }
				: component,
		);
		const resolution = {
			...initial.catalog.resolution,
			components: initial.catalog.resolution.components.map((row) =>
				row.componentId === 'optional'
					? {
							...row,
							blockers: [{ code: 'unsupported-profile' as const, profile: 'unsupported-v1' }],
						}
					: row,
			),
			requiredOrder: initial.catalog.resolution.requiredOrder.filter(
				(row) => row.componentId !== 'optional',
			),
		};
		const f = fixture(
			{ ...initial, catalog: { ...initial.catalog, components, resolution } },
			undefined,
			['independent'],
		);
		f.coordinator.openWindow('w1', 'First');
		f.coordinator.openProject('w1', 'a');
		await tick();
		expect(f.hosts.get('w1')!.list()).toHaveLength(2);
		expect(
			f.calls.some((call) => call.startsWith('optional') || call.startsWith('independent')),
		).toBe(false);
		const review = f.coordinator.review({ kind: 'recheck' });
		expect(
			review.instances
				.find((row) => row.componentId === 'independent')!
				.blockers.some((blocker) => blocker.code === 'entry-unavailable'),
		).toBe(true);
	});
});

describe('real Rust catalog handoff', () => {
	it('captures the real catalog and reserves live definitions without importing named modules', async () => {
		const generated = await generateManifestRuntimeCatalog();
		const catalog = generated.catalog as ManifestRuntimeCatalog;
		const projects = [{ id: 'a', name: 'First registration' }];
		const contexts = catalog.components.flatMap((component) =>
			(component.scope === 'application' ? [null] : ['a']).map((projectId) => ({
				packageId: component.packageId,
				componentId: component.componentId,
				projectId,
			})),
		);
		const snapshot = {
			complete: true,
			source: { association: 'rust-catalog-source', revision: 0 },
			catalog,
			artifacts: catalog.packages.map((pkg) => ({
				packageId: pkg.packageId,
				artifactId: `artifact-${pkg.packageId.split('/').at(-1)}`,
				version: pkg.version,
				fingerprint: catalog.fingerprints.find((row) => row.packageId === pkg.packageId)!.sha256,
			})),
			projects,
			windows: [],
			instances: [],
			applications: catalog.components.map(({ packageId, componentId }) => ({
				packageId,
				componentId,
				choice: 'disabled',
			})),
			overrides: contexts
				.filter((row) => row.projectId !== null)
				.map((row) => ({ ...row, choice: 'inherit' })),
			prerequisites: contexts.map((row) => ({ ...row, blockers: [] })),
			retryPolicy: 'automatic',
		};
		const source = new EnablementLiveSource(snapshot, catalog.caseId);
		const activate = vi.fn();
		const coordinator = new EnablementLiveCoordinator({
			source,
			entries: catalog.components.map(({ packageId, componentId, entry }) => ({
				packageId,
				componentId,
				entry,
				implementation: { activate },
			})),
			createAssembly({ recordSetup }) {
				const host = createHost({ recordSetup });
				return { host, dispose: () => host.dispose() };
			},
		});
		cleanups.push(() => coordinator.shutdown());
		coordinator.openWindow('real', 'Real catalog');
		coordinator.openProject('real', 'a');
		await tick();
		expect(coordinator.snapshot().planning.catalog).toEqual(catalog);
		expect(coordinator.snapshot().planning.instances).toHaveLength(catalog.components.length);
		expect(coordinator.review({ kind: 'recheck' }).starts).toEqual([]);
		expect(activate).not.toHaveBeenCalled();
	}, 220_000);
});

describe('in-memory source ownership and strict captures', () => {
	it('distinguishes lost delivery from rollback after a successful in-memory mutation', async () => {
		const f = fixture();
		f.coordinator.openWindow('w1', 'First');
		await tick();
		let failDelivery!: () => void;
		const delivery = new Promise<void>((_resolve, reject) => {
			failDelivery = () => reject(new Error('lost delivery'));
		});
		f.source.nextWrite({ delivery });
		const completion = choose(f, provider);
		expect(f.source.read().applications.find((row) => row.componentId === 'provider')!.choice).toBe(
			'enabled',
		);
		failDelivery();
		expect((await completion).write).toBe('unknown');
		expect(f.calls).toHaveLength(0);
		expect(f.coordinator.snapshot().unavailable).toBe(true);
	});
	it('consumes refused reviews without changing choices or queuing an explicit retry', async () => {
		const f = fixture();
		f.coordinator.openWindow('w1', 'First');
		await tick();
		f.source.nextWrite({ refuse: true });
		const review = f.coordinator.review({
			kind: 'application-choice',
			component: provider,
			choice: 'enabled',
		});
		expect((await f.coordinator.confirm(review, { consent: true })).write).toBe('refused');
		expect(() => f.coordinator.confirm(review, { consent: true })).toThrow('Foreign');
		expect(f.source.read().source.revision).toBe(0);
		await choose(f, provider);
		expect(f.calls).toHaveLength(1);
	});
	it('copies and deeply freezes captures; rejects incomplete, accessor and excess fields', () => {
		const initial = structuredClone(input());
		const source = new EnablementLiveSource(initial, caseId);
		expect(Object.isFrozen(source.read().catalog.components[0])).toBe(true);
		expect(source.read()).not.toBe(initial);
		expect(() => new EnablementLiveSource({ ...initial, complete: false }, caseId)).toThrow();
		expect(() => new EnablementLiveSource({ ...initial, extra: true }, caseId)).toThrow();
		const getter = vi.fn(() => []);
		Object.defineProperty(initial, 'applications', { get: getter });
		expect(() => new EnablementLiveSource(initial, caseId)).toThrow();
		expect(getter).not.toHaveBeenCalled();
	});
	it('validates stamps at execution, including prerequisite ABA; holds delivery independently', async () => {
		const source = new EnablementLiveSource(input(), caseId);
		const execution = barrier();
		const delivery = barrier();
		source.nextWrite({ execution: execution.promise, delivery: delivery.promise });
		const stamp = source.read().source;
		const admitted = source.admit(stamp, {});
		expect(admitted.accepted).toBe(true);
		if (!admitted.accepted) {
			throw new Error('Expected admission');
		}
		source.setPrerequisites({ ...provider, projectId: null }, ['permission']);
		source.setPrerequisites({ ...provider, projectId: null }, []);
		expect(source.read().source.revision).toBe(stamp.revision + 2);
		execution.release();
		await tick();
		let completed = false;
		void admitted.completion.then(() => {
			completed = true;
		});
		await tick();
		expect(completed).toBe(false);
		delivery.release();
		expect(await admitted.completion).toEqual({ status: 'conflict' });
		expect(source.read().source.revision).toBe(stamp.revision + 2);
	});
	it('advances successful no-op stamps synchronously before notification and refuses concurrent admission', async () => {
		const source = new EnablementLiveSource(input(), caseId);
		const stamp = source.read().source;
		const owner = {};
		const events: number[] = [];
		const release = source.subscribe((event) => {
			expect(event.owner).toBe(owner);
			events.push(source.read().source.revision);
		});
		const delivery = barrier();
		source.nextWrite({ delivery: delivery.promise });
		const admission = source.admit(stamp, owner);
		expect(admission.accepted).toBe(true);
		expect(events).toEqual([stamp.revision + 1]);
		expect(source.admit(source.read().source, {})).toEqual({ accepted: false });
		expect(() => source.subscribe(() => {})).toThrow('capacity');
		delivery.release();
		if (admission.accepted) {
			expect(await admission.completion).toEqual({ status: 'saved-to-memory' });
		}
		release();
	});
});
