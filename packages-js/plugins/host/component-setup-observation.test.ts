import { describe, expect, it, vi } from 'vitest';
import type { CommandComponentHost, SetupObservation } from './command-component-host';
import type { CommandContext } from './command-component-model';
import type { Dispose } from '../index';
import { createHost, dependency, descriptor, provider, publish } from './command-component-fixture';

describe('internal host project reference lookup', () => {
	it('returns the exact live reference and excludes foreign host openings', () => {
		const host = createHost();
		const other = createHost();
		const local = host.openProject('project', 'Local');
		const foreign = other.openProject('project', 'Foreign');
		expect(host.projectReference(local.openingId)).toBe(local);
		expect(host.projectReference(foreign.openingId)).toBeUndefined();
		expect(other.projectReference(local.openingId)).toBeUndefined();
		expect(other.projectReference(foreign.openingId)).toBe(foreign);
		host.dispose();
		other.dispose();
	});

	it('forgets closed openings and returns a fresh reference after reopening the same project', () => {
		const host = createHost();
		const first = host.openProject('project', 'Project');
		host.closeProject(first);
		expect(host.projectReference(first.openingId)).toBeUndefined();
		const reopened = host.openProject('project', 'Project');
		expect(reopened).not.toBe(first);
		expect(reopened.openingId).not.toBe(first.openingId);
		expect(host.projectReference(reopened.openingId)).toBe(reopened);
		expect(host.projectReference(first.openingId)).toBeUndefined();
		host.dispose();
		expect(host.projectReference(reopened.openingId)).toBeUndefined();
	});
});

describe('internal host invalidation observation', () => {
	it.each(['subscription', 'mutation'] as const)(
		'lets the owner catch the first list failure during %s delivery',
		(phase) => {
			const host = createHost();
			host.register(descriptor('one'));
			const failure = new Error('snapshot acquisition failed');
			const failures: unknown[] = [];
			const snapshots: ReturnType<typeof host.list>[] = [];
			const list = vi.spyOn(host, 'list');
			const failNextRead = () => {
				list.mockImplementationOnce(() => {
					throw failure;
				});
			};
			if (phase === 'subscription') {
				failNextRead();
			}
			const unsubscribe = host.subscribeInvalidation(() => {
				try {
					snapshots.push(host.list());
				} catch (error) {
					failures.push(error);
				}
			});
			if (phase === 'mutation') {
				failNextRead();
				host.activate('one');
			}
			expect(failures).toEqual([failure]);
			expect(list).toHaveBeenCalledTimes(phase === 'subscription' ? 1 : 2);
			host.deactivate('one');
			expect(snapshots.at(-1)).toMatchObject([{ slotId: 'one', status: 'disabled' }]);
			unsubscribe();
			list.mockRestore();
			host.dispose();
		},
	);

	it('isolates callback errors and guards lifecycle reentry on initial and mutation delivery', () => {
		const host = createHost();
		host.register(descriptor('one'));
		const reentryErrors: unknown[] = [];
		const throwing = vi.fn(() => {
			throw new Error('observer failed');
		});
		const sibling = vi.fn();
		host.subscribeInvalidation(throwing);
		host.subscribeInvalidation(() => {
			try {
				host.activate('one');
			} catch (error) {
				reentryErrors.push(error);
			}
		});
		host.subscribeInvalidation(sibling);
		expect(host.get('one')?.status).toBe('disabled');
		expect(host.activate('one').status).toBe('active');
		expect(throwing).toHaveBeenCalledTimes(2);
		expect(sibling).toHaveBeenCalledTimes(2);
		expect(reentryErrors).toHaveLength(2);
		for (const error of reentryErrors) {
			expect(error).toBeInstanceOf(Error);
			expect((error as Error).message).toContain('busy');
		}
		expect(host.get('one')?.errors).toEqual([]);
		expect(host.setupObservationHealthy).toBe(true);
		host.dispose();
		expect(sibling).toHaveBeenCalledTimes(2);
		expect(() => host.subscribeInvalidation(sibling)).toThrow('disposed');
	});

	it('supports independent subscriptions, idempotent release, and removal during delivery', () => {
		const host = createHost();
		const listener = vi.fn();
		const first = host.subscribeInvalidation(listener);
		const second = host.subscribeInvalidation(listener);
		first();
		first();
		host.register(descriptor('one'));
		expect(listener).toHaveBeenCalledTimes(3);
		second();
		let removeLater: Dispose = () => undefined;
		host.subscribeInvalidation(() => removeLater());
		const later = vi.fn();
		removeLater = host.subscribeInvalidation(later);
		host.activate('one');
		expect(listener).toHaveBeenCalledTimes(3);
		expect(later).toHaveBeenCalledOnce();
		host.dispose();
	});
});

describe('internal component setup observation', () => {
	it('records entry before worker-source/context construction and failure before the callback', () => {
		const events: SetupObservation[] = [];
		const callback = vi.fn();
		const failure = new Error('source construction failed');
		const host = createHost({
			recordSetup: (event) => events.push(event),
			workerModules: (identity) => {
				expect(events).toEqual([
					{ slotId: 'one', attemptId: identity.activationId, phase: 'entered' },
				]);
				throw failure;
			},
		});
		host.register(descriptor('one', callback));
		expect(() => host.activate('one')).toThrow(failure);
		expect(callback).not.toHaveBeenCalled();
		expect(events.map((event) => event.phase)).toEqual(['entered', 'failed']);
		expect(events[1]).toEqual({ ...events[0], phase: 'failed' });
		expect(host.get('one')).toMatchObject({ status: 'failed', instanceId: undefined });
		expect(host.setupObservationHealthy).toBe(true);
		host.dispose();
	});

	it('records success after publication and active status, without recording already-active setup', () => {
		const events: SetupObservation[] = [];
		const host: CommandComponentHost = createHost({
			recordSetup: (event) => {
				expect(Object.isFrozen(event)).toBe(true);
				if (event.phase === 'succeeded') {
					expect(host.get(event.slotId)).toMatchObject({
						status: 'active',
						instanceId: event.attemptId,
					});
					expect(host.unavailableRequiredPublications('consumer')).toEqual([]);
				}
				events.push(event);
			},
		});
		host.register(provider());
		host.register(descriptor('consumer', undefined, { dependencies: [dependency()] }));
		const first = host.activate('provider');
		expect(events).toEqual([
			{ slotId: 'provider', attemptId: first.instanceId, phase: 'entered' },
			{ slotId: 'provider', attemptId: first.instanceId, phase: 'succeeded' },
		]);
		expect(host.activate('provider')).toEqual(first);
		expect(events).toHaveLength(2);
		host.deactivate('provider');
		const second = host.activate('provider');
		expect(second.instanceId).not.toBe(first.instanceId);
		expect(events[2]).toEqual({
			slotId: 'provider',
			attemptId: second.instanceId,
			phase: 'entered',
		});
		expect(host.setupObservationHealthy).toBe(true);
		host.dispose();
	});

	it('records only the failed provider, not its unattempted requested consumer', () => {
		const events: SetupObservation[] = [];
		const consumer = vi.fn();
		const host = createHost({ recordSetup: (event) => events.push(event) });
		host.register(
			provider(() => {
				throw new Error('provider failed');
			}),
		);
		host.register(descriptor('consumer', consumer, { dependencies: [dependency()] }));
		expect(() => host.activate('consumer')).toThrow('provider failed');
		expect(consumer).not.toHaveBeenCalled();
		expect(host.get('consumer')?.status).toBe('failed');
		expect(events).toEqual([
			{ slotId: 'provider', attemptId: expect.any(String), phase: 'entered' },
			{ slotId: 'provider', attemptId: events[0]!.attemptId, phase: 'failed' },
		]);
		expect(host.unavailableRequiredPublications('consumer')).toEqual([]);
		host.dispose();
	});

	it.each(['callback', 'publication'] as const)(
		'records %s failure only after revocation and failed-setup cleanup',
		(kind) => {
			const events: SetupObservation[] = [];
			const cleanup = vi.fn();
			let context: CommandContext;
			const host: CommandComponentHost = createHost({
				recordSetup: (event) => {
					if (event.phase === 'failed') {
						expect(cleanup).toHaveBeenCalledOnce();
						expect(context.signal.aborted).toBe(true);
						expect(host.get('provider')).toMatchObject({
							status: 'failed',
							instanceId: undefined,
						});
					}
					events.push(event);
				},
			});
			host.register(
				provider((value) => {
					context = value;
					value.own(cleanup);
					if (kind === 'callback') {
						publish(value);
						throw new Error('own callback failed');
					}
				}),
			);
			expect(() => host.activate('provider')).toThrow();
			expect(events.map((event) => event.phase)).toEqual(['entered', 'failed']);
			expect(host.setupObservationHealthy).toBe(true);
			host.dispose();
		},
	);

	it('reports exact active publication loss, excludes optional/inactive providers, and expires old activations', () => {
		const host = createHost();
		let release!: () => void;
		host.register(
			provider((context) => {
				release = publish(context);
			}),
		);
		host.register(provider(undefined, 'other'));
		host.register(descriptor('consumer', undefined, { dependencies: [dependency()] }));
		host.register(
			descriptor('optional', undefined, { dependencies: [dependency('provider', true)] }),
		);
		host.register(descriptor('other-consumer', undefined, { dependencies: [dependency('other')] }));
		host.register(
			descriptor('missing-consumer', undefined, { dependencies: [dependency('missing')] }),
		);
		expect(host.unavailableRequiredPublications('consumer')).toEqual([]);
		expect(host.unavailableRequiredPublications('missing-consumer')).toEqual([]);
		const first = host.activate('provider');
		host.activate('consumer');
		host.activate('optional');
		host.activate('other');
		release();
		const unavailable = host.unavailableRequiredPublications('consumer');
		expect(unavailable).toEqual([
			{ alias: 'analysis', providerSlot: 'provider', activationId: first.instanceId },
		]);
		expect(Object.isFrozen(unavailable)).toBe(true);
		expect(Object.isFrozen(unavailable[0])).toBe(true);
		expect(host.get('consumer')?.status).toBe('disabled');
		expect(host.get('provider')?.status).toBe('active');
		expect(host.get('optional')?.status).toBe('active');
		expect(host.unavailableRequiredPublications('optional')).toEqual([]);
		expect(host.unavailableRequiredPublications('other-consumer')).toEqual([]);
		host.deactivate('provider');
		expect(host.unavailableRequiredPublications('consumer')).toEqual([]);
		const second = host.activate('provider');
		expect(second.instanceId).not.toBe(first.instanceId);
		expect(host.unavailableRequiredPublications('consumer')).toEqual([]);
		release();
		expect(host.unavailableRequiredPublications('consumer')).toEqual([
			{ alias: 'analysis', providerSlot: 'provider', activationId: second.instanceId },
		]);
		expect(unavailable[0]?.activationId).toBe(first.instanceId);
		host.dispose();
	});

	it.each(['entered', 'succeeded', 'failed'] as const)(
		'isolates a throwing %s recorder and keeps observation unhealthy permanently',
		(phase) => {
			const cleanup = vi.fn();
			const failure = new Error('plugin failure');
			const sinkError = new Error('private sink error');
			const host = createHost({
				recordSetup: (event) => {
					if (event.phase === phase) {
						throw sinkError;
					}
				},
			});
			host.register(
				provider((context) => {
					context.own(cleanup);
					publish(context);
					if (phase === 'failed') {
						throw failure;
					}
				}),
			);
			expect(host.setupObservationHealthy).toBe(true);
			if (phase === 'failed') {
				expect(() => host.activate('provider')).toThrow(failure);
				expect(cleanup).toHaveBeenCalledOnce();
			} else {
				expect(host.activate('provider').status).toBe('active');
				expect(host.get('provider')?.errors).toEqual([]);
				expect(cleanup).not.toHaveBeenCalled();
			}
			expect(host.setupObservationHealthy).toBe(false);
			expect(host.get('provider')?.errors).not.toContain(sinkError.message);
			host.register(descriptor('healthy'));
			expect(host.activate('healthy').status).toBe('active');
			expect(host.setupObservationHealthy).toBe(false);
			host.dispose();
			expect(cleanup).toHaveBeenCalledOnce();
		},
	);

	it.each(['entered', 'succeeded', 'failed'] as const)(
		'guards lifecycle reentry from the %s recorder without replacing plugin outcomes',
		(phase) => {
			const callback = vi.fn();
			const host: CommandComponentHost = createHost({
				recordSetup: (event) => {
					if (event.phase === phase) {
						host.activate('other');
					}
				},
			});
			host.register(descriptor('other', callback));
			host.register(
				descriptor('one', () => {
					if (phase === 'failed') {
						throw new Error('original setup error');
					}
				}),
			);
			if (phase === 'failed') {
				expect(() => host.activate('one')).toThrow('original setup error');
			} else {
				expect(host.activate('one').status).toBe('active');
				expect(host.get('one')?.errors).toEqual([]);
			}
			expect(callback).not.toHaveBeenCalled();
			expect(host.get('other')?.status).toBe('disabled');
			expect(host.setupObservationHealthy).toBe(false);
			host.dispose();
		},
	);
});
