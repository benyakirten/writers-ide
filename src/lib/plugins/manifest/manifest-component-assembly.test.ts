// @vitest-environment node
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { execFileSync } from 'node:child_process';
import { closeSync, openSync, readSync } from 'node:fs';
import type { FrontendContext, FrontendEntry, ProjectReference } from '@writers-ide/plugins';
import { CommandComponentHost } from '../../../../packages-js/plugins/host/command-component-host';
import type { ComponentDescriptor } from '../../../../packages-js/plugins/host/command-component-model';
import { createHost } from '../../../../packages-js/plugins/host/command-component-fixture';
import {
	ManifestRuntimeCoordinator,
	type ManifestAssemblyBridge,
	type ManifestEnablementChoice,
	type ManifestWindowOptions,
	type TrustedManifestEntry,
} from './manifest-component-assembly';
import {
	MANIFEST_RUNTIME_LIMITS,
	parseManifestRuntimeCatalog,
	type ManifestRuntimeCatalog,
	type ManifestRuntimeComponent,
	type ManifestRuntimeIdentity,
} from './manifest-runtime-catalog';
import * as services from '../../../../tooling/manifest-runtime/fixtures/packages/services/entry.js';
import * as consumers from '../../../../tooling/manifest-runtime/fixtures/packages/consumers/entry.js';
import * as blocked from '../../../../tooling/manifest-runtime/fixtures/packages/blocked/entry.js';
import * as extras from '../../../../tooling/manifest-runtime/fixtures/packages/extras/entry.js';

const caseId = 'manifest-runtime-v1';
let generated: ManifestRuntimeCatalog;
const cleanup: (() => void)[] = [];
afterEach(() => {
	for (const dispose of cleanup.splice(0).reverse()) {
		dispose();
	}
});
beforeAll(() => {
	execFileSync(process.execPath, ['tooling/manifest-runtime/generate.mjs'], {
		cwd: process.cwd(),
		timeout: 210_000,
		maxBuffer: 1_048_576,
	});
	const file = openSync('tooling/manifest-runtime/generated/catalog.json', 'r');
	try {
		const bytes = Buffer.alloc(MANIFEST_RUNTIME_LIMITS.jsonBytes + 1);
		let used = 0;
		while (used < bytes.length) {
			const count = readSync(file, bytes, used, bytes.length - used, null);
			if (count === 0) {
				break;
			}
			used += count;
		}
		generated = parseManifestRuntimeCatalog(bytes.subarray(0, used), caseId);
	} finally {
		closeSync(file);
	}
}, 220_000);

const id = (pkg: string, componentId: string): ManifestRuntimeIdentity => ({
	packageId: `@fixture/${pkg}`,
	componentId,
});
const editor = id('services', 'editor');
const global = id('services', 'global');
const consumer = id('consumers', 'consumer');
const panel = id('consumers', 'panel');

const readApi = { id: 'fixture/read', major: 1 };
const globalApi = { id: 'fixture/global', major: 1 };
const schema = {
	'~standard': {
		version: 1 as const,
		vendor: 'assembly-test',
		validate: (value: unknown) => ({ value }),
	},
};
const readCommand = { id: 'fixture/read-command', major: 1, args: schema, result: schema };
const identityKey = (value: ManifestRuntimeIdentity) =>
	JSON.stringify([value.packageId, value.componentId]);
const contextKey = (value: ManifestRuntimeIdentity, project: ProjectReference | null) =>
	JSON.stringify([value.packageId, value.componentId, project?.openingId ?? null]);
function choices(
	catalog: ManifestRuntimeCatalog,
	projects = ['first', 'second'],
): ManifestEnablementChoice[] {
	return catalog.components.flatMap((component) =>
		(component.scope === 'application' ? [null] : projects).map((projectId) => ({
			packageId: component.packageId,
			componentId: component.componentId,
			projectId,
			enabled: true,
		})),
	);
}
function coordinator(catalog = generated) {
	const result = new ManifestRuntimeCoordinator(catalog, catalog.caseId);
	cleanup.push(() => result.dispose());
	return result;
}
function fixture(catalog = generated) {
	const contexts = new Map<string, FrontendContext<unknown>>();
	const events: string[] = [];
	const modules: Record<string, FrontendEntry<unknown>> = {
		'@fixture/services': services,
		'@fixture/consumers': consumers,
		'@fixture/blocked': blocked,
		'@fixture/extras': extras,
	};
	const entries: TrustedManifestEntry<unknown>[] = catalog.components.map((component) => ({
		packageId: component.packageId,
		componentId: component.componentId,
		entry: component.entry,
		implementation: {
			activate(context) {
				contexts.set(contextKey(context.identity, context.project), context);
				events.push(`start:${component.componentId}:${context.project?.id ?? 'application'}`);
				context.own(() =>
					events.push(`stop:${component.componentId}:${context.project?.id ?? 'application'}`),
				);
				return modules[component.packageId]?.activate(context);
			},
		},
	}));
	return {
		entries,
		contexts,
		events,
		choices: choices(catalog),
		context(identity: ManifestRuntimeIdentity, project: ProjectReference | null) {
			const value = contexts.get(contextKey(identity, project));
			if (!value) {
				throw new Error('Expected activated fixture context');
			}
			return value;
		},
	};
}
function rejection(action: () => unknown): string {
	try {
		action();
		return 'not rejected';
	} catch (error) {
		return error instanceof Error ? error.message : 'unknown rejection';
	}
}
function bridge(host = createHost()): ManifestAssemblyBridge<unknown> {
	return { host, dispose: () => host.dispose() };
}
function open(
	c: ManifestRuntimeCoordinator,
	f: ReturnType<typeof fixture>,
	name = 'window',
	createAssembly: ManifestWindowOptions<unknown>['createAssembly'] = () => bridge(),
) {
	return c.openWindow({ id: name, entries: f.entries, choices: f.choices, createAssembly });
}

// Synthetic normalized inputs exercise owner policy boundaries, not Rust resolution correctness.
function synthetic(
	count = 4,
	scope: ManifestRuntimeComponent['scope'] = 'project',
): ManifestRuntimeCatalog {
	const components: ManifestRuntimeComponent[] = Array.from({ length: count }, (_, index) => ({
		packageId: 'synthetic',
		componentId: `component-${index}`,
		displayName: 'Component',
		description: 'Owner unit fixture',
		scope,
		entry: 'entry.js',
		styles: [],
		runtimeProfile: 'writers-ide.frontend/1',
		defaultEnabled: true,
		capabilities: [],
		permissions: [],
		provides: [],
		commands: [],
		dependencies: [],
	}));
	return {
		schemaVersion: 1,
		caseId,
		supportedProfiles: ['writers-ide.frontend/1'],
		fingerprints: [{ packageId: 'synthetic', sha256: '0'.repeat(64) }],
		packages: [
			{
				packageId: 'synthetic',
				version: '1.0.0',
				displayName: 'Synthetic',
				description: 'Owner unit fixture',
			},
		],
		components,
		resolution: {
			components: components.map((value) => ({
				packageId: value.packageId,
				componentId: value.componentId,
				blockers: [],
				dependencies: [],
			})),
			requiredOrder: components.map((value) => ({
				packageId: value.packageId,
				componentId: value.componentId,
			})),
			requiredCycles: [],
		},
	};
}
function chain(reason: string): ManifestRuntimeCatalog {
	const source = synthetic();
	const permissions: ManifestRuntimeComponent['permissions'][number][] = [];
	if (reason === 'native' || reason === 'mixed') {
		permissions.push({ operation: 'project.files.read', resource: 'project' });
	}
	if (reason === 'content' || reason === 'mixed') {
		permissions.push({ operation: 'project.content.read', resource: 'project' });
	}
	const components = source.components.map((component, index) => ({
		...component,
		dependencies:
			index === 1 || index === 2
				? [
						{
							alias: 'required',
							provider: { packageId: 'synthetic', componentId: `component-${index - 1}` },
							version: null,
							optional: false,
							binding: 'instance' as const,
							apis: [],
							commands: [],
						},
					]
				: [],
		permissions: index === 0 ? permissions : [],
		styles: index === 0 && reason === 'styles' ? ['style.css'] : [],
	}));
	const resolutions = components.map((value, index) => ({
		packageId: value.packageId,
		componentId: value.componentId,
		blockers:
			reason !== 'unsupported' || index === 3
				? []
				: index === 0
					? [{ code: 'unsupported-profile' as const, profile: 'unsupported' }]
					: [{ code: 'required-dependency' as const, alias: 'required' }],
		dependencies: value.dependencies.map((dependency) => ({
			alias: dependency.alias,
			binding: 'same-project-opening' as const,
			issues: reason === 'unsupported' ? [{ code: 'provider-blocked' as const }] : [],
		})),
	}));
	return {
		...source,
		components,
		resolution: {
			...source.resolution,
			components: resolutions,
			requiredOrder: source.resolution.requiredOrder.filter(
				(_, index) => reason !== 'unsupported' || index === 3,
			),
		},
	};
}

describe('manifest component assembly from real Rust output', () => {
	it('maps required aliases, lifecycle-only prerequisites and commands into a complete no-native context', async () => {
		const f = fixture();
		const c = coordinator();
		const owner = open(c, f);
		const project = owner.openProject('first', 'First');
		expect(f.events).toEqual([]);
		owner.activate(consumer, project);
		expect(f.events).toEqual([
			'start:editor:first',
			'start:global:application',
			'start:consumer:first',
		]);
		const ctx = f.context(consumer, project);
		expect(ctx.project).toBe(project);
		expect(ctx.projects).toBeNull();
		expect(ctx.apis.get<{ read(): string }>('editor', readApi)?.read()).toBe(project.openingId);
		expect(await ctx.commands.execute('editor', 'read', readCommand, 'copied')).toBe('copied');
		for (const context of f.contexts.values()) {
			expect(context.native).toEqual({ projectFiles: null, externalLinks: null });
			expect(Object.isFrozen(context.native)).toBe(true);
		}
		expect(owner.list().find((row) => row.componentId === 'unsupported')?.admission).toBe(
			'blocked',
		);
		expect(owner.list().find((row) => row.componentId === 'restricted')?.blockers).toContain(
			'native-services-unavailable',
		);
		expect(owner.list().find((row) => row.componentId === 'styled')?.blockers).toContain(
			'stylesheet-loading-unavailable',
		);
		expect(() => owner.deactivate(editor, project)).toThrow(/cascade/);
		owner.deactivate(editor, project, { cascade: true });
		expect(f.events.slice(-2)).toEqual(['stop:consumer:first', 'stop:editor:first']);
		expect(f.context(global, null).signal.aborted).toBe(false);
	});

	it('preserves unavailable optional aliases while project leases stay independently routed', async () => {
		const f = fixture();
		f.choices = f.choices.map((choice) => ({
			...choice,
			enabled: !(choice.componentId === 'editor' && choice.projectId === 'first'),
		}));
		const owner = open(coordinator(), f);
		const first = owner.openProject('first', 'First');
		const second = owner.openProject('second', 'Second');
		owner.activate(panel, null);
		owner.activate(global, null);
		const ctx = f.context(panel, null);
		expect(ctx.apis.get('wrong-version', globalApi)).toBeNull();
		expect(() => ctx.apis.get('selected', readApi)).toThrow(/route/);
		const absent = ctx.projects!.connect(first);
		const available = ctx.projects!.connect(second);
		expect(available.get('selected', readApi)).toBeNull();
		owner.activate(consumer, second);
		expect(absent.get('selected', readApi)).toBeNull();
		expect(absent.commands.isAvailable('selected', 'read', readCommand)).toBe(false);
		await expect(
			absent.commands.execute('selected', 'read', readCommand, 'x'),
		).rejects.toMatchObject({ code: 'unavailable' });
		expect(available.get<{ read(): string }>('selected', readApi)?.read()).toBe(second.openingId);
		expect(await available.commands.execute('selected', 'read', readCommand, 'ok')).toBe('ok');
		expect(() => available.get('wrong-version', globalApi)).toThrow(/route/);
	});

	it('captures enablement, entry identity/path and activation callbacks before caller mutation', () => {
		const catalog = structuredClone(generated);
		const f = fixture(catalog);
		const c = coordinator(catalog);
		const owner = open(c, f);
		const replacement = vi.fn();
		for (const choice of f.choices) {
			Object.assign(choice, { enabled: false, projectId: 'changed' });
		}
		for (const entry of f.entries) {
			Object.assign(entry, {
				entry: 'changed.js',
				packageId: 'changed',
				implementation: { activate: replacement },
			});
		}
		f.choices.length = 0;
		f.entries.length = 0;
		Object.assign(catalog.components[0], { entry: 'changed.js' });
		const project = owner.openProject('first', 'First');
		owner.activate(consumer, project);
		expect(replacement).not.toHaveBeenCalled();
		expect(f.context(consumer, project).signal.aborted).toBe(false);
	});

	it('captures the original trusted implementation receiver as well as its activation method', () => {
		const catalog = synthetic(1, 'application');
		const f = fixture(catalog);
		const receivers: unknown[] = [];
		const original: FrontendEntry<unknown> = {
			activate() {
				receivers.push(this);
			},
		};
		f.entries[0] = { ...f.entries[0], implementation: original };
		const owner = open(coordinator(catalog), f);
		Object.assign(f.entries[0], { implementation: { activate() {} } });
		owner.activate(catalog.components[0], null);
		expect(receivers).toHaveLength(1);
		expect(receivers[0]).toBe(original);
	});

	it('rejects absent choices before host creation or project mutation, without using defaults', () => {
		const f = fixture();
		const c = coordinator();
		const factory = vi.fn(() => bridge());
		expect(() =>
			c.openWindow({ id: 'missing', entries: f.entries, choices: [], createAssembly: factory }),
		).toThrow(/explicit fixture/);
		expect(factory).not.toHaveBeenCalled();
		f.choices = f.choices.filter((choice) => choice.projectId !== 'second');
		const host = createHost();
		const openProject = vi.spyOn(host, 'openProject');
		const owner = open(c, f, 'valid', () => bridge(host));
		expect(() => owner.openProject('second', 'Second')).toThrow(/explicit fixture/);
		expect(openProject).not.toHaveBeenCalled();
		expect(f.events).toEqual([]);
	});
});

describe('manifest admission closure policy with synthetic normalized catalogs', () => {
	it.each([
		'disabled',
		'missing-entry',
		'mismatched-entry',
		'native',
		'content',
		'mixed',
		'styles',
		'unsupported',
	])('refuses the entire required closure for %s before any closure callback', (reason) => {
		const catalog = chain(reason);
		const f = fixture(catalog);
		if (reason === 'disabled') {
			f.choices = f.choices.map((choice) => ({
				...choice,
				enabled: choice.componentId !== 'component-0',
			}));
		}
		if (reason === 'missing-entry') {
			f.entries = f.entries.filter((entry) => entry.componentId !== 'component-0');
		}
		if (reason === 'mismatched-entry') {
			f.entries = f.entries.map((entry) => ({
				...entry,
				entry: entry.componentId === 'component-0' ? 'wrong.js' : entry.entry,
			}));
		}
		const host = createHost();
		const owner = open(coordinator(catalog), f, 'window', () => bridge(host));
		const project = owner.openProject('first', 'First');
		for (const component of catalog.components.slice(0, 3)) {
			expect(() => owner.activate(component, project)).toThrow(/not admitted/);
		}
		expect(f.events).toEqual([]);
		expect(host.list()).toHaveLength(1);
		expect(owner.list().filter((row) => row.admission === 'blocked')).toHaveLength(3);
		owner.activate(catalog.components[3], project);
		expect(f.events).toEqual(['start:component-3:first']);
	});
});

class RegistrationFailureHost extends CommandComponentHost {
	failAt = 0;
	registrations = 0;
	readonly references: ProjectReference[] = [];
	readonly order: string[] = [];
	constructor() {
		super({
			locale: {
				snapshot: () => ({ languageTag: 'en', direction: 'ltr' }),
				subscribe(listener) {
					listener(this.snapshot());
					return () => {};
				},
			},
		});
	}
	override register(descriptor: ComponentDescriptor) {
		this.registrations++;
		this.order.push(`register:${descriptor.slotId}`);
		if (this.registrations === this.failAt) {
			throw new Error('injected registration failure');
		}
		return super.register(descriptor);
	}
	override openProject(id: string, name: string) {
		const reference = super.openProject(id, name);
		this.references.push(reference);
		return reference;
	}
	override closeProject(reference: ProjectReference) {
		this.order.push(`close:${reference.id}`);
		return super.closeProject(reference);
	}
	override unregister(slot: string, options: { readonly cascade?: boolean } = {}) {
		this.order.push(`unregister:${slot}`);
		return super.unregister(slot, options);
	}
}

describe('manifest owner opening lifetime and rollback', () => {
	it('closes a failed opening after one successful registration, unregisters descriptors and recovers ID/capacity', () => {
		const catalog = synthetic(8);
		const f = fixture(catalog);
		const host = new RegistrationFailureHost();
		const owner = open(coordinator(catalog), f, 'window', () => bridge(host));
		const unrelated = owner.openProject('second', 'Second');
		owner.activate(catalog.components[0], unrelated);
		const oldRows = owner.list();
		const oldSlots = host.list();
		host.failAt = host.registrations + 2;
		const notices: number[] = [];
		owner.subscribe((rows) => notices.push(rows.length));
		expect(() => owner.openProject('first', 'First')).toThrow('injected registration failure');
		const failed = host.references.at(-1)!;
		expect(() => host.selectProject(failed)).toThrow(/live opening/);
		expect(host.list()).toEqual(oldSlots);
		expect(owner.list()).toEqual(oldRows);
		expect(notices.length).toBeGreaterThanOrEqual(2);
		expect(notices.every((count) => count === 8)).toBe(true);
		expect(host.order.slice(-2)[0]).toBe('close:first');
		expect(host.order.at(-1)).toMatch(/^unregister:/);
		expect(f.context(catalog.components[0], unrelated).signal.aborted).toBe(false);
		host.failAt = 0;
		const retry = owner.openProject('first', 'Retry');
		expect(retry.openingId).not.toBe(failed.openingId);
		expect(host.list()).toHaveLength(16);
		expect(f.events).toEqual(['start:component-0:second']);
	});

	it('revokes old leases and unregisters descriptors on close, then recovers fresh slots on reopen', async () => {
		const f = fixture();
		const host = createHost();
		const owner = open(coordinator(), f, 'window', () => bridge(host));
		const first = owner.openProject('first', 'First');
		const second = owner.openProject('second', 'Second');
		owner.activate(consumer, first);
		owner.activate(consumer, second);
		owner.activate(panel, null);
		const app = f.context(panel, null);
		const oldLease = app.projects!.connect(first);
		const otherLease = app.projects!.connect(second);
		const oldContext = f.context(editor, first);
		const oldSlots = owner
			.list()
			.filter((row) => row.project === first)
			.map((row) => row.slotId)
			.filter((slot) => slot !== undefined);
		owner.selectProject(second);
		expect(oldLease.get<{ read(): string }>('selected', readApi)?.read()).toBe(first.openingId);
		owner.closeProject(first);
		expect(oldLease.signal.aborted).toBe(true);
		expect(oldContext.signal.aborted).toBe(true);
		for (const slot of oldSlots) {
			expect(host.get(slot)).toBeUndefined();
		}
		expect(otherLease.signal.aborted).toBe(false);
		expect(app.signal.aborted).toBe(false);
		const reopened = owner.openProject('first', 'Reopened');
		owner.activate(consumer, reopened);
		expect(reopened.openingId).not.toBe(first.openingId);
		expect(f.context(editor, reopened).identity.activationId).not.toBe(
			oldContext.identity.activationId,
		);
		expect(
			owner
				.list()
				.filter((row) => row.project === reopened)
				.every((row) => !row.slotId || !oldSlots.includes(row.slotId)),
		).toBe(true);
		expect(() => app.projects!.connect(first)).toThrow(/live opening/);
		await expect(
			oldLease.commands.execute('selected', 'read', readCommand, 'old'),
		).rejects.toMatchObject({ code: 'revoked' });
		expect(await otherLease.commands.execute('selected', 'read', readCommand, 'other')).toBe(
			'other',
		);
	});

	it('retains rollback failure diagnostics and capacity until failed cleanup is retried', () => {
		const catalog = synthetic(2);
		const f = fixture(catalog);
		const host = new RegistrationFailureHost();
		const owner = open(coordinator(catalog), f, 'window', () => bridge(host));
		host.failAt = 2;
		const close = vi.spyOn(host, 'closeProject').mockImplementationOnce(() => {
			throw new Error('injected close failure');
		});
		expect(() => owner.openProject('first', 'First')).toThrow(/rollback failed/);
		expect(owner.diagnostics().owner).toContain('project-opening-rollback-failed');
		expect(() => owner.openProject('first', 'Retry')).toThrow(/already owned/);
		const partial = owner.list().find((row) => row.runtime !== null)!;
		expect(partial).toBeDefined();
		for (const row of owner.list()) {
			expect(row.admission).toBe('blocked');
			expect(row.blockers).toContain('project-opening-not-ready');
		}
		expect(() => owner.activate(partial, partial.project)).toThrow(/not ready/);
		expect(() => owner.selectProject(partial.project)).toThrow(/not ready/);
		expect(() => owner.planDeactivation(partial, partial.project)).toThrow(/not ready/);
		expect(() => owner.deactivate(partial, partial.project)).toThrow(/not ready/);
		expect(f.events).toEqual([]);
		close.mockRestore();
		owner.closeProject(host.references[0]);
		expect(host.list()).toHaveLength(0);
		host.failAt = 0;
		expect(owner.openProject('first', 'Retry').openingId).not.toBe(host.references[0].openingId);
	});
});

describe('manifest fixture bounds, identity and failure ownership', () => {
	it('supports two independent hosts with two openings and sixteen project slots each; refuses excess before mutation', () => {
		const catalog = synthetic(8);
		const c = coordinator(catalog);
		const hosts = [new RegistrationFailureHost(), new RegistrationFailureHost()];
		const fixtures = [fixture(catalog), fixture(catalog)];
		const owners = hosts.map((host, index) =>
			open(c, fixtures[index], `window-${index}`, () => bridge(host)),
		);
		const refs = owners.map((owner) => [
			owner.openProject('first', 'First'),
			owner.openProject('second', 'Second'),
		]);
		for (let index = 0; index < owners.length; index++) {
			const owner = owners[index];
			const host = hosts[index];
			expect(host.list()).toHaveLength(16);
			const before = owner.list();
			const opens = host.references.length;
			const registrations = host.registrations;
			expect(() => owner.openProject('third', 'Third')).toThrow(/capacity/);
			expect(host.references).toHaveLength(opens);
			expect(host.registrations).toBe(registrations);
			expect(owner.list()).toEqual(before);
			owners[index].activate(catalog.components[0], refs[index][0]);
			expect(() => owner.selectProject(refs[1 - index][0])).toThrow(/live opening|foreign/);
		}
		const factory = vi.fn(() => bridge());
		expect(() =>
			c.openWindow({
				id: 'third',
				entries: fixtures[0].entries,
				choices: fixtures[0].choices,
				createAssembly: factory,
			}),
		).toThrow(/capacity/);
		expect(factory).not.toHaveBeenCalled();
		owners[0].closeProject(refs[0][0]);
		expect(hosts[0].list()).toHaveLength(8);
		expect(hosts[1].list()).toHaveLength(16);
		owners[0].openProject('first', 'Reopened');
		expect(hosts[0].list()).toHaveLength(16);
		owners[0].dispose();
		expect(() => open(c, fixture(catalog), 'third')).not.toThrow();
	});

	it('keeps maximum canonical identities and delimiter-like component pairs distinct without oversized slots', () => {
		const source = synthetic(3, 'application');
		const maximum = `@${'a'.repeat(256)}/${'b'.repeat(256)}`;
		const identities = [
			{ packageId: maximum, componentId: 'c'.repeat(256) },
			{ packageId: 'a-b', componentId: 'c' },
			{ packageId: 'a', componentId: 'b-c' },
		];
		const catalog: ManifestRuntimeCatalog = {
			...source,
			packages: identities.map(({ packageId }) => ({ ...source.packages[0], packageId })),
			fingerprints: identities.map(({ packageId }) => ({ packageId, sha256: '0'.repeat(64) })),
			components: source.components.map((component, index) => ({
				...component,
				...identities[index],
			})),
			resolution: {
				components: identities.map((identity) => ({ ...identity, blockers: [], dependencies: [] })),
				requiredOrder: identities,
				requiredCycles: [],
			},
		};
		const f = fixture(catalog);
		const owner = open(coordinator(catalog), f);
		for (const identity of identities) {
			owner.activate(identity, null);
		}
		const slots = owner.list().map((row) => row.slotId);
		const uniqueSlots = new Set(slots);
		expect(uniqueSlots.size).toBe(3);
		expect(owner.list().every((row) => row.slotId!.length < 256)).toBe(true);
		expect([...f.contexts.values()].map((ctx) => identityKey(ctx.identity))).toEqual(
			identities.map(identityKey),
		);
	});

	it('captures the window identity before callers can mutate their options', () => {
		const catalog = synthetic(1, 'application');
		const f = fixture(catalog);
		const c = coordinator(catalog);
		const options: ManifestWindowOptions<unknown> = {
			id: 'original',
			entries: f.entries,
			choices: f.choices,
			createAssembly: () => bridge(),
		};
		const owner = c.openWindow(options);
		Object.assign(options, { id: 'changed' });
		owner.dispose();
		expect(() => open(c, fixture(catalog), 'original')).not.toThrow();
	});

	it('rejects window creation from cleanup throughout coordinator disposal', () => {
		const catalog = synthetic(1, 'application');
		const f = fixture(catalog);
		const c = coordinator(catalog);
		const factory = vi.fn(() => bridge());
		let rejected = '';
		f.entries = f.entries.map((entry) => ({
			...entry,
			implementation: {
				activate(context) {
					context.own(() => {
						rejected = rejection(() =>
							c.openWindow({
								id: 'reentrant',
								entries: f.entries,
								choices: f.choices,
								createAssembly: factory,
							}),
						);
					});
				},
			},
		}));
		const owner = open(c, f);
		owner.activate(catalog.components[0], null);
		c.dispose();
		expect(rejected).toMatch(/unavailable/);
		expect(factory).not.toHaveBeenCalled();
		expect(owner.list()).toEqual([]);
	});

	it('recovers coordinator capacity after factory or application registration failure', () => {
		const catalog = synthetic(2, 'application');
		const f = fixture(catalog);
		const c = coordinator(catalog);
		expect(() =>
			open(c, f, 'window', () => {
				throw new Error('factory failure');
			}),
		).toThrow('factory failure');
		const host = new RegistrationFailureHost();
		host.failAt = 2;
		const dispose = vi.fn(() => host.dispose());
		expect(() => open(c, f, 'window', () => ({ host, dispose }))).toThrow(
			'injected registration failure',
		);
		expect(dispose).toHaveBeenCalledOnce();
		expect(() => host.activate(host.list()[0].slotId)).toThrow(/disposed/);
		expect(f.events).toEqual([]);
		expect(() => open(c, fixture(catalog), 'window')).not.toThrow();
	});

	it('keeps successfully started providers on setup failure while cleaning the failed consumer', () => {
		const f = fixture();
		const failedCleanup = vi.fn();
		f.entries = f.entries.map((entry) =>
			entry.componentId === 'consumer'
				? {
						...entry,
						implementation: {
							activate(context) {
								context.own(failedCleanup);
								throw new Error('consumer setup failure');
							},
						},
					}
				: entry,
		);
		const owner = open(coordinator(), f);
		const project = owner.openProject('first', 'First');
		expect(() => owner.activate(consumer, project)).toThrow('consumer setup failure');
		expect(failedCleanup).toHaveBeenCalledOnce();
		expect(f.context(editor, project).signal.aborted).toBe(false);
		expect(f.context(global, null).signal.aborted).toBe(false);
		expect(
			owner.list().find((row) => identityKey(row) === identityKey(consumer))?.runtime?.status,
		).toBe('failed');
	});

	it('rejects lifecycle reentry from activation and cleanup and removes live presentations on disposal', () => {
		const base = synthetic(1, 'application');
		const catalog: ManifestRuntimeCatalog = {
			...base,
			components: base.components.map((component) => ({
				...component,
				capabilities: ['contributions.view'],
			})),
		};
		const f = fixture(catalog);
		const c = coordinator(catalog);
		const host = createHost();
		const disposed = vi.fn(() => host.dispose());
		let context!: FrontendContext<unknown>;

		const rejections: string[] = [];
		const checkBusy = vi.fn(() => {
			rejections.push(rejection(() => owner.dispose()));
			rejections.push(rejection(() => owner.openProject('first', 'First')));
			rejections.push(rejection(() => c.dispose()));
		});
		f.entries = [
			{
				...f.entries[0],
				implementation: {
					activate(value) {
						context = value;
						checkBusy();
						value.contributions.view({
							id: 'local',
							name: 'View',
							presentation: { label: 'fixture' },
						});
						value.own(checkBusy);
					},
				},
			},
		];
		const owner = open(c, f, 'window', () => ({ host, dispose: disposed }));
		owner.activate(catalog.components[0], null);
		expect(host.presentations()).toHaveLength(1);
		owner.dispose();
		expect(checkBusy).toHaveBeenCalledTimes(2);
		expect(rejections).toHaveLength(6);
		for (const message of rejections) {
			expect(message).toMatch(/busy/);
		}
		expect(context.signal.aborted).toBe(true);
		expect(host.presentations()).toEqual([]);
		expect(owner.list()).toEqual([]);
		expect(disposed).toHaveBeenCalledOnce();
		owner.dispose();
		expect(disposed).toHaveBeenCalledOnce();
	});

	it('attributes command diagnostics and strips raw adapter exceptions from host-side snapshots', async () => {
		const f = fixture();
		const owner = open(coordinator(), f, 'window', ({ diagnostics }) => ({
			...bridge(createHost({ diagnostics })),
			errors: [
				{
					placementId: 'placement',
					runtimeId: 'runtime',
					kind: 'view',
					error: new Error('secret'),
				},
			],
		}));
		const project = owner.openProject('first', 'First');
		owner.activate(consumer, project);
		const ctx = f.context(consumer, project);
		await expect(ctx.commands.execute('editor', 'read', readCommand, 42)).rejects.toBeDefined();
		expect(owner.diagnostics().command).toMatchObject({
			callerInstanceId: ctx.identity.activationId,
			commandId: 'read',
		});
		expect(owner.diagnostics().adapters).toEqual([
			{ placementId: 'placement', runtimeId: 'runtime', kind: 'view' },
		]);
		expect(JSON.stringify(owner.diagnostics())).not.toContain('secret');
	});

	it('isolates snapshot failures and rejects reentry without partially disposing another host', async () => {
		const f = fixture();
		const c = coordinator();
		const first = open(c, f, 'first');
		const secondFixture = fixture();
		const second = open(c, secondFixture, 'second');
		second.activate(global, null);
		const healthyContext = secondFixture.context(global, null);
		const rejections: string[] = [];
		const listener = vi.fn(() => {
			rejections.push(rejection(() => first.openProject('first', 'First')));
			rejections.push(rejection(() => first.dispose()));
			rejections.push(rejection(() => c.dispose()));
		});
		const stop = first.subscribe(listener);
		first.subscribe(() => {
			throw new Error('private listener exception');
		});
		first.subscribe(async () => {
			throw new Error('private async listener exception');
		});
		const peer = vi.fn();
		first.subscribe(peer);
		first.activate(global, null);
		await Promise.resolve();
		expect(listener).toHaveBeenCalledTimes(2);
		expect(peer).toHaveBeenCalledTimes(2);
		expect(rejections).toHaveLength(6);
		for (const message of rejections) {
			expect(message).toMatch(/busy/);
		}
		expect(healthyContext.signal.aborted).toBe(false);
		expect(first.diagnostics().owner).toContain('snapshot-listener-failed');
		expect(JSON.stringify(first.diagnostics())).not.toContain('private');
		stop();
		stop();
		first.deactivate(global, null);
		expect(listener).toHaveBeenCalledTimes(2);
		const notifications = peer.mock.calls.length;
		first.dispose();
		first.dispose();
		expect(first.list()).toEqual([]);
		expect(peer).toHaveBeenCalledTimes(notifications);
		expect(healthyContext.signal.aborted).toBe(false);
		expect(() => first.openProject('first', 'First')).toThrow(/disposed/);
	});
});
