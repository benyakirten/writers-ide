import { describe, expect, it, vi } from 'vitest';
import {
	capture,
	compatible,
	published,
	type CommandContext,
	type ComponentDescriptor,
	type Dependency,
	type Entry,
} from './command-component-model';
import {
	createHost,
	descriptor,
	declaration,
	contract,
	publish,
} from './command-component-fixture';
import { api, api2 } from './api/component-api-fixture';
import {
	application,
	projectProvider,
	selected,
	target,
} from './projects/component-project-fixture';
import type { CommandInvoker } from '../commands';
import type { ComponentApis } from '../frontend';

type Unavailable = Extract<Dependency, { binding: 'unavailable' }>;
function unavailable(declaredBinding: Unavailable['declaredBinding'] = 'instance'): Unavailable {
	return {
		binding: 'unavailable',
		declaredBinding,
		provider: { ...target },
		optional: true,
		alias: 'service',
		apis: [{ ...api }],
		commands: [{ ...declaration, alias: 'run' }],
	};
}
function appProvider(slot = 'provider'): ComponentDescriptor {
	return descriptor(
		slot,
		(context) => {
			context.apis.provide(api, () => ({ read: () => 'application' }));
			publish(context);
		},
		{
			identity: { ...target, projectOpeningId: null },
			provides: [api],
			commands: [declaration],
			capabilities: ['contributions.command'],
		},
	);
}
async function absent(apis: Pick<ComponentApis, 'get' | 'subscribe'>, commands: CommandInvoker) {
	expect(apis.get('service', api)).toBeNull();
	expect(commands.isAvailable('service', 'run', contract)).toBe(false);
	await expect(commands.execute('service', 'run', contract, null)).rejects.toMatchObject({
		code: 'unavailable',
	});
}

describe('unavailable optional dependency capture', () => {
	it('copies and freezes identity, route, aliases and all requested contracts', () => {
		const input = unavailable();
		const captured = capture(descriptor('consumer', undefined, { dependencies: [input] }))
			.dependencies[0];
		expect(captured).toEqual(input);
		expect(captured).not.toBe(input);
		if (captured.binding !== 'unavailable') {
			throw new Error('Expected unavailable target');
		}
		expect(captured.provider).not.toBe(input.provider);
		for (const value of [
			captured,
			captured.provider,
			captured.apis,
			captured.apis![0],
			captured.commands,
			captured.commands[0],
		]) {
			expect(Object.isFrozen(value)).toBe(true);
		}
		Object.assign(input.provider, { packageId: 'changed' });
		Object.assign(input.commands[0], { alias: 'changed', contractId: 'changed' });
		Object.assign(input.apis![0], { id: 'changed' });
		Object.assign(input, { declaredBinding: 'selected-project', alias: 'changed' });
		expect(captured.provider).toEqual(target);
		expect(captured.declaredBinding).toBe('instance');
		expect(captured.alias).toBe('service');
		expect(captured.commands[0]).toEqual({ ...declaration, alias: 'run' });
		expect(captured.apis![0]).toEqual(api);
	});

	it.each([
		{ optional: false },
		{ optional: undefined },
		{ declaredBinding: 'other' },
		{ providerSlot: 'forbidden' },
		{ provider: { ...target, packageId: 'Bad_ID' } },
		{ provider: { ...target, componentId: '' } },
		{ alias: 'Bad_alias' },
		{ apis: [{ id: ' ', major: 1 }] },
		{ commands: [{ ...declaration, major: 0, alias: 'run' }] },
		{
			commands: [
				{ ...declaration, alias: 'run' },
				{ ...declaration, alias: 'run' },
			],
		},
	])('rejects malformed unavailable metadata atomically: %j', (extra) => {
		const host = createHost();
		expect(() =>
			host.register(
				descriptor('consumer', undefined, {
					dependencies: [{ ...unavailable(), ...extra } as Dependency],
				}),
			),
		).toThrow();
		expect(host.list()).toEqual([]);
		host.dispose();
	});

	it('requires application scope for selected routes but permits project instance routes', () => {
		const host = createHost();
		const project = host.openProject('project', 'Project');
		const identity = {
			packageId: 'consumer',
			componentId: 'main',
			projectOpeningId: project.openingId,
		};
		expect(() =>
			host.register(
				descriptor('bad', undefined, { identity, dependencies: [unavailable('selected-project')] }),
			),
		).toThrow(/application consumer/);
		expect(() =>
			host.register(descriptor('good', undefined, { identity, dependencies: [unavailable()] })),
		).not.toThrow();
		host.activate('good');
		host.dispose();
	});

	it('rejects duplicate declared identity/routes, including mixed compatible targets', () => {
		const host = createHost();
		host.register(appProvider());
		for (const second of [
			{ ...unavailable(), alias: 'second' },
			{ ...selected(), alias: 'second' },
			{ alias: 'second', providerSlot: 'provider', optional: true, commands: [] },
		] satisfies Dependency[]) {
			const first =
				second.binding === 'selected-project' ? unavailable('selected-project') : unavailable();
			expect(() =>
				host.register(descriptor('consumer', undefined, { dependencies: [first, second] })),
			).toThrow(/Duplicate/);
		}
		expect(() =>
			capture(
				descriptor('distinct-routes', undefined, {
					dependencies: [unavailable(), { ...unavailable('selected-project'), alias: 'second' }],
				}),
			),
		).not.toThrow();
		host.dispose();
	});

	it('rejects duplicate identity/routes when a previously absent compatible slot arrives', () => {
		const host = createHost();
		host.register(
			descriptor('consumer', undefined, {
				dependencies: [
					unavailable(),
					{
						alias: 'second',
						providerSlot: 'provider',
						optional: true,
						commands: [],
					},
				],
			}),
		);
		expect(() => host.register(appProvider())).toThrow(/Duplicate/);
		expect(host.get('provider')).toBeUndefined();
		host.dispose();
	});
});

describe('unavailable optional target routing', () => {
	it.each([
		'missing',
		'missing-selected',
		'version-mismatch',
		'version-mismatch-selected',
		'instance-scope-mismatch',
		'selected-scope-mismatch',
	] as const)('keeps %s targets unavailable in both registration orders', async (reason) => {
		for (const providerFirst of [false, true]) {
			const host = createHost();
			const project = host.openProject('project', 'Project');
			const selectedRoute = reason === 'selected-scope-mismatch' || reason.endsWith('-selected');
			const provider =
				reason === 'instance-scope-mismatch' || reason === 'version-mismatch-selected'
					? projectProvider(project)
					: appProvider();
			const setup = vi.fn(provider.activate);
			const trackedProvider = { ...provider, activate: setup };
			let context!: CommandContext;
			const registerConsumer = () =>
				host.register(
					descriptor(
						'consumer',
						(value) => {
							context = value;
						},
						{
							dependencies: [unavailable(selectedRoute ? 'selected-project' : 'instance')],
						},
					),
				);
			if (!providerFirst) {
				registerConsumer();
			}
			if (!reason.startsWith('missing')) {
				host.register(trackedProvider);
			}
			if (providerFirst) {
				registerConsumer();
			}
			host.activate('consumer');
			expect(setup).not.toHaveBeenCalled();
			const lease = selectedRoute ? context.projects!.connect(project) : null;
			const apis = lease ?? context.apis;
			const commands = lease?.commands ?? context.commands;
			const apiListener = vi.fn();
			const commandListener = vi.fn();
			apis.subscribe('service', api, apiListener);
			commands.subscribeAvailability('service', 'run', contract, commandListener);
			expect(apiListener.mock.calls).toEqual([[null]]);
			expect(commandListener.mock.calls).toEqual([[false]]);
			await absent(apis, commands);
			if (!reason.startsWith('missing')) {
				host.activate('provider');
				await absent(apis, commands);
				host.deactivate('provider');
				expect(host.get('consumer')?.status).toBe('active');
				host.activate('provider');
				await absent(apis, commands);
			}
			expect(apiListener.mock.calls).toEqual([[null]]);
			expect(commandListener.mock.calls).toEqual([[false]]);
			host.dispose();
		}
	});

	it('does not bind a version-incompatible selected edge to a provider used by a compatible consumer', async () => {
		const host = createHost();
		const project = host.openProject('project', 'Project');
		host.register(projectProvider(project));
		const bad = application(host, undefined, { dependencies: [unavailable('selected-project')] });
		let good!: CommandContext;
		host.register(
			descriptor(
				'good',
				(value) => {
					good = value;
				},
				{ dependencies: [{ ...selected(), alias: 'service' }] },
			),
		);
		host.activate('good');
		const badLease = bad.projects.connect(project);
		const goodLease = good.projects!.connect(project);
		await absent(badLease, badLease.commands);
		host.activate('provider');
		expect(goodLease.get('service', api)?.read()).toBe('project');
		expect(await goodLease.commands.execute('service', 'run', contract, 42)).toBe(42);
		await absent(badLease, badLease.commands);
		host.dispose();
	});

	it('does not bind an unavailable instance edge while a required compatible consumer uses the same provider', async () => {
		const host = createHost();
		host.register(appProvider());
		const bad = application(host, undefined, { dependencies: [unavailable()] });
		let good!: CommandContext;
		host.register(
			descriptor(
				'good',
				(value) => {
					good = value;
				},
				{
					dependencies: [
						{
							alias: 'service',
							providerSlot: 'provider',
							apis: [api],
							commands: [{ ...declaration, alias: 'run' }],
						},
					],
				},
			),
		);
		host.activate('good');
		expect(good.apis.get('service', api)?.read()).toBe('application');
		expect(await good.commands.execute('service', 'run', contract, 42)).toBe(42);
		await absent(bad.apis, bad.commands);
		expect(host.planDeactivation('provider')).toEqual(['good', 'provider']);
		expect(() => host.deactivate('provider')).toThrow(/cascade/);
		host.deactivate('provider', { cascade: true });
		expect(host.get('application')?.status).toBe('active');
		await absent(bad.apis, bad.commands);
		host.dispose();
	});

	it('keeps compatible leases independent across admitted and absent openings', async () => {
		const host = createHost();
		const first = host.openProject('first', 'First');
		const second = host.openProject('second', 'Second');
		const context = application(host, undefined, {
			dependencies: [{ ...selected(), alias: 'service' }],
		});
		const absentLease = context.projects.connect(first);
		const availableLease = context.projects.connect(second);
		host.register(projectProvider(second));
		host.activate('provider');
		await absent(absentLease, absentLease.commands);
		expect(availableLease.get('service', api)?.read()).toBe('second');
		host.selectProject(first);
		expect(await availableLease.commands.execute('service', 'run', contract, 7)).toBe(7);
		absentLease.dispose();
		expect(availableLease.signal.aborted).toBe(false);
		expect(availableLease.get('service', api)?.read()).toBe('second');
		host.dispose();
	});

	it.each(['instance', 'selected-project'] as const)(
		'checks contracts, routes and stale lifetimes before %s absence',
		async (route) => {
			const host = createHost();
			const project = host.openProject('project', 'Project');
			const context = application(host, undefined, { dependencies: [unavailable(route)] });
			const lease = context.projects.connect(project);
			const correct = route === 'instance' ? context.apis : lease;
			const commands = route === 'instance' ? context.commands : lease.commands;
			const wrong = route === 'instance' ? lease : context.apis;
			const wrongCommands = route === 'instance' ? lease.commands : context.commands;
			expect(() => correct.get('service', api2)).toThrow(/Undeclared/);
			expect(() => correct.subscribe('service', api2, () => {})).toThrow(/Undeclared/);
			expect(() => correct.get('missing', api)).toThrow(/Undeclared/);
			const badContract = { ...contract, major: 2 };
			expect(() => commands.isAvailable('service', 'run', badContract)).toThrow(
				expect.objectContaining({ code: 'contract-mismatch' }),
			);
			await expect(commands.execute('service', 'run', badContract, null)).rejects.toMatchObject({
				code: 'contract-mismatch',
			});
			expect(() => wrong.get('service', api)).toThrow(/route/);
			expect(() => wrong.subscribe('service', api, () => {})).toThrow(/route/);
			expect(() => wrongCommands.isAvailable('service', 'run', contract)).toThrow(
				expect.objectContaining({ code: 'invalid-reference' }),
			);
			expect(() =>
				wrongCommands.subscribeAvailability('service', 'run', contract, () => {}),
			).toThrow(expect.objectContaining({ code: 'invalid-reference' }));
			await expect(wrongCommands.execute('service', 'run', contract, null)).rejects.toMatchObject({
				code: 'invalid-reference',
			});
			await absent(correct, commands);
			host.deactivate('application');
			host.activate('application');
			expect(() => correct.get('service', api)).toThrow(/revoked/);
			expect(() => correct.subscribe('service', api, () => {})).toThrow(/revoked/);
			expect(() => commands.isAvailable('service', 'run', contract)).toThrow(
				expect.objectContaining({ code: 'revoked' }),
			);
			await expect(commands.execute('service', 'run', contract, null)).rejects.toMatchObject({
				code: 'revoked',
			});
			host.dispose();
		},
	);

	it.each(['dispose', 'close'] as const)(
		'revokes unavailable lease handles on %s without affecting other openings',
		async (action) => {
			const host = createHost();
			const first = host.openProject('first', 'First');
			const second = host.openProject('second', 'Second');
			const context = application(host, undefined, {
				dependencies: [unavailable('selected-project')],
			});
			const stale = context.projects.connect(first);
			const surviving = context.projects.connect(second);
			if (action === 'close') {
				host.closeProject(first);
			} else {
				stale.dispose();
			}
			expect(() => stale.get('service', api)).toThrow(/revoked/);
			expect(() => stale.commands.isAvailable('service', 'run', contract)).toThrow(
				expect.objectContaining({ code: 'revoked' }),
			);
			await expect(stale.commands.execute('service', 'run', contract, null)).rejects.toMatchObject({
				code: 'revoked',
			});
			expect(surviving.signal.aborted).toBe(false);
			await absent(surviving, surviving.commands);
			expect(host.get('application')?.status).toBe('active');
			host.dispose();
		},
	);

	it('keeps an unavailable consumer active on provider command loss and unregistration', async () => {
		const host = createHost();
		let release!: () => void;
		host.register({
			...appProvider(),
			activate(context) {
				context.apis.provide(api, () => ({ read: () => 'provider' }));
				release = publish(context);
			},
		});
		const context = application(host, undefined, { dependencies: [unavailable()] });
		host.activate('provider');
		release();
		expect(host.get('application')?.status).toBe('active');
		await absent(context.apis, context.commands);
		host.unregister('provider');
		expect(host.get('application')?.status).toBe('active');
		await absent(context.apis, context.commands);
		host.dispose();
	});

	it('does not let unavailable lifecycle-only edges influence activation or removal plans', () => {
		const host = createHost();
		const provider = appProvider();
		host.register(provider);
		host.register(
			descriptor('consumer', undefined, {
				dependencies: [{ ...unavailable(), apis: [], commands: [] }],
			}),
		);
		host.activate('consumer');
		expect(host.get('provider')?.status).toBe('disabled');
		host.activate('provider');
		const entry: Entry = { descriptor: provider, status: 'active', errors: [] };
		expect(compatible(entry, { ...unavailable(), apis: [], commands: [] })).toBe(false);
		expect(published(entry, { ...unavailable(), apis: [], commands: [] })).toBe(false);
		expect(host.planDeactivation('provider')).toEqual(['provider']);
		host.unregister('provider');
		expect(host.get('consumer')?.status).toBe('active');
		host.dispose();
	});
});
