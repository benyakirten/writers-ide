// @vitest-environment node
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { generateManifestRuntimeCatalog } from '../../../../../tooling/manifest-runtime/generate.mjs';
import { EnablementPlanner } from './planner';
import {
	ENABLEMENT_PLANNER_LIMITS,
	componentKey,
	contextKey,
	instanceKey,
	type ApplicationChoice,
	type EnablementInstanceTarget,
	type EnablementPreview,
	type EnablementSnapshot,
} from './model';
import {
	captureManifestRuntimeCatalog,
	parseManifestRuntimeCatalog,
	type ManifestRuntimeCatalog,
	type ManifestRuntimeComponent,
	type ManifestRuntimeDependency,
	type ManifestRuntimeIdentity,
} from '../../manifest/manifest-runtime-catalog';

// A planner must never import the executable entries named by the real catalog.
vi.mock('../../../../../tooling/manifest-runtime/fixtures/packages/services/entry.js', () => {
	throw new Error('Planning imported a service entry');
});
vi.mock('../../../../../tooling/manifest-runtime/fixtures/packages/consumers/entry.js', () => {
	throw new Error('Planning imported a consumer entry');
});
vi.mock('../../../../../tooling/manifest-runtime/fixtures/packages/blocked/entry.js', () => {
	throw new Error('Planning imported a blocked entry');
});
vi.mock('../../../../../tooling/manifest-runtime/fixtures/packages/extras/entry.js', () => {
	throw new Error('Planning imported an extras entry');
});

type Mutable<T> = { -readonly [K in keyof T]: Mutable<T[K]> };
type Input = Mutable<EnablementSnapshot>;
const caseId = 'enablement-behavior-v1';
const identity = (componentId: string): ManifestRuntimeIdentity => ({
	packageId: '@fixture/planner',
	componentId,
});
const provider = identity('provider');
const consumer = identity('consumer');
const leaf = identity('leaf');
const optional = identity('optional');
const unrelated = identity('unrelated');

function dependency(target: ManifestRuntimeIdentity, optional = false): ManifestRuntimeDependency {
	return {
		alias: target.componentId,
		provider: target,
		version: null,
		optional,
		binding: 'instance',
		apis: [],
		commands: [],
	};
}
function declaration(
	component: ManifestRuntimeIdentity,
	scope: ManifestRuntimeComponent['scope'] = 'project',
	dependencies: readonly ManifestRuntimeDependency[] = [],
): ManifestRuntimeComponent {
	return {
		...component,
		displayName: component.componentId,
		description: `Test declaration for ${component.componentId}.`,
		scope,
		entry: 'entry.js',
		styles: [],
		runtimeProfile: 'fixture-v1',
		defaultEnabled: true,
		capabilities: [],
		permissions: [],
		provides: [],
		commands: [],
		dependencies,
	};
}
function catalog(components: readonly ManifestRuntimeComponent[]): ManifestRuntimeCatalog {
	const rows = components.map((component) => ({
		packageId: component.packageId,
		componentId: component.componentId,
		blockers: [],
		dependencies: component.dependencies.map((edge) => {
			const target = components.find(
				(candidate) => componentKey(candidate) === componentKey(edge.provider),
			);
			return {
				alias: edge.alias,
				binding:
					target?.scope === 'application'
						? ('same-window' as const)
						: ('same-project-opening' as const),
				issues: [],
			};
		}),
	}));
	const requiredOrder = components.map(({ packageId, componentId }) => ({
		packageId,
		componentId,
	}));
	return captureManifestRuntimeCatalog(
		{
			schemaVersion: 1,
			caseId,
			supportedProfiles: ['fixture-v1'],
			fingerprints: [{ packageId: provider.packageId, sha256: 'a'.repeat(64) }],
			packages: [
				{
					packageId: provider.packageId,
					version: '1.0.0',
					displayName: 'Planner fixture',
					description: 'Synthetic declarations for focused enablement behavior tests.',
				},
			],
			components,
			resolution: { components: rows, requiredOrder, requiredCycles: [] },
		},
		caseId,
	);
}
function graph(applicationProvider = false): ManifestRuntimeCatalog {
	return catalog([
		declaration(provider, applicationProvider ? 'application' : 'project'),
		declaration(consumer, 'project', [dependency(provider)]),
		declaration(leaf, 'project', [dependency(consumer)]),
		declaration(optional),
		declaration(unrelated),
	]);
}
function snapshot(source = graph(), choice: ApplicationChoice = 'disabled'): Input {
	const projects = ['a', 'b', 'closed'].map((id) => ({ id, name: `Project ${id}` }));
	const windows = ['w1', 'w2'].map((id) => ({
		id,
		name: `Window ${id}`,
		openings: ['a', 'b'].map((projectId) => ({ id: `${id}-${projectId}`, projectId })),
	}));
	const contexts = source.components.flatMap((component) => {
		const projectIds =
			component.scope === 'application' ? [null] : projects.map((project) => project.id);
		return projectIds.map((projectId) => ({
			packageId: component.packageId,
			componentId: component.componentId,
			projectId,
		}));
	});
	const instances = windows.flatMap((window) =>
		source.components.flatMap((component) => {
			const openings =
				component.scope === 'application' ? [{ id: null, projectId: null }] : window.openings;
			return openings.map((opening) => ({
				packageId: component.packageId,
				componentId: component.componentId,
				projectId: opening.projectId,
				windowId: window.id,
				openingId: opening.id,
				status: 'inactive' as const,
				activationId: null,
				unavailableRequiredPublications: [],
				history: { blocked: false, setup: 'not-run' as const },
			}));
		}),
	);
	return structuredClone({
		complete: true,
		source: { association: 'fixture-source', revision: 10 },
		catalog: structuredClone(source) as Mutable<ManifestRuntimeCatalog>,
		artifacts: source.packages.map((pkg) => ({
			packageId: pkg.packageId,
			artifactId: `artifact-${pkg.packageId.split('/')[1]}`,
			version: pkg.version,
			fingerprint: source.fingerprints.find((row) => row.packageId === pkg.packageId)!.sha256,
		})),
		projects,
		windows,
		applications: source.components.map(({ packageId, componentId }) => ({
			packageId,
			componentId,
			choice,
		})),
		overrides: contexts
			.filter((row) => row.projectId !== null)
			.map((row) => ({ ...row, projectId: row.projectId!, choice: 'inherit' as const })),
		prerequisites: contexts.map((row) => ({ ...row, blockers: [] })),
		instances,
		retryPolicy: 'automatic',
	}) as Input;
}
function planner(input: EnablementSnapshot) {
	return new EnablementPlanner(input, input.catalog.caseId);
}
function projectRequest(
	component = consumer,
	projectId = 'a',
	choice: 'enabled' | 'disabled' | 'inherit' = 'enabled',
) {
	return { kind: 'project-choice' as const, component, projectId, choice };
}
function context(preview: EnablementPreview, component = consumer, projectId: string | null = 'a') {
	const key = contextKey({ ...component, projectId });
	const result = preview.contexts.find((row) => contextKey(row) === key);
	expect(result, key).toBeDefined();
	return result!;
}
function instance(
	input: EnablementSnapshot,
	component = consumer,
	windowId = 'w1',
	projectId: string | null = 'a',
) {
	const result = input.instances.find(
		(row) =>
			componentKey(row) === componentKey(component) &&
			row.windowId === windowId &&
			row.projectId === projectId,
	);
	expect(result).toBeDefined();
	return result!;
}
function target(row: EnablementInstanceTarget): EnablementInstanceTarget {
	return {
		packageId: row.packageId,
		componentId: row.componentId,
		projectId: row.projectId,
		windowId: row.windowId,
		openingId: row.openingId,
	};
}
function change(
	component: ManifestRuntimeIdentity,
	projectId: string | null,
	before: string,
	after: string,
	reason = 'requested',
) {
	return { component, projectId, before, after, reason };
}
function codes(preview: EnablementPreview, component = consumer, projectId: string | null = 'a') {
	return context(preview, component, projectId).blockers.map((row) => row.code);
}
function activateAll(input: Input): void {
	for (const row of input.instances) {
		row.status = 'active';
		row.activationId = `activation-${instanceKey(row)}`;
		row.history.setup = 'succeeded';
	}
}
function assertFrozen(value: unknown): void {
	if (value !== null && typeof value === 'object') {
		expect(Object.isFrozen(value)).toBe(true);
		for (const child of Object.values(value)) {
			assertFrozen(child);
		}
	}
}

let generated: ManifestRuntimeCatalog;
beforeAll(async () => {
	const result = await generateManifestRuntimeCatalog();
	generated = parseManifestRuntimeCatalog(result.bytes, result.catalog.caseId);
	expect(generated).toEqual(result.catalog);
}, 220_000);

describe('pure enablement choice composition', () => {
	it('uses real Rust declarations/resolution at the package and component bounds without loading entries', () => {
		expect(generated.packages).toHaveLength(ENABLEMENT_PLANNER_LIMITS.packages);
		expect(generated.components).toHaveLength(ENABLEMENT_PLANNER_LIMITS.components);
		const input = snapshot(generated, 'enabled');
		const result = planner(input).preview({ kind: 'recheck' });
		expect(result.changes).toEqual([]);
		expect(result.instances).toHaveLength(input.instances.length);
		const restricted = generated.components.find((row) => row.componentId === 'restricted')!;
		const styled = generated.components.find((row) => row.componentId === 'styled')!;
		const unsupported = generated.components.find((row) => row.componentId === 'unsupported')!;
		expect(codes(result, restricted)).toContain('native-unavailable');
		expect(codes(result, styled)).toContain('styles-unavailable');
		expect(codes(result, unsupported)).toContain('static');
	});

	it('composes only required project providers, without changing defaults or another registration', () => {
		const input = snapshot(
			catalog([
				declaration(provider),
				declaration(optional),
				declaration(consumer, 'project', [dependency(provider), dependency(optional, true)]),
				declaration(unrelated),
			]),
		);
		const result = planner(input).preview(projectRequest());
		expect(result.changes).toHaveLength(2);
		expect(result.changes).toEqual(
			expect.arrayContaining([
				change(consumer, 'a', 'inherit', 'enabled'),
				change(provider, 'a', 'inherit', 'enabled', 'required-provider'),
			]),
		);
		expect(result.requiresConsent).toBe(true);
		expect(context(result)).toMatchObject({
			applicationChoice: 'disabled',
			projectChoice: 'enabled',
			before: 'disabled',
			effective: 'enabled',
			blockers: [],
		});
		expect(context(result, provider, 'b').effective).toBe('disabled');
		expect(context(result, optional).effective).toBe('disabled');
		expect(result.starts).toHaveLength(4);
		for (const windowId of ['w1', 'w2']) {
			const rows = result.starts.filter((row) => row.windowId === windowId);
			expect(rows.map((row) => row.componentId)).toEqual(['provider', 'consumer']);
			expect(rows.every((row) => row.projectId === 'a')).toBe(true);
		}
		expect(result.instances).toHaveLength(input.instances.length);
		expect(result.contexts).toHaveLength(12);
	});

	it('starts a transitive required closure provider-first and leaves unrelated rows idle', () => {
		const input = snapshot();
		const result = planner(input).preview(projectRequest(leaf));
		expect(result.changes).toHaveLength(3);
		for (const windowId of ['w1', 'w2']) {
			const rows = result.starts.filter((row) => row.windowId === windowId);
			expect(rows.map((row) => row.componentId)).toEqual(['provider', 'consumer', 'leaf']);
		}
		expect(context(result, leaf).required).toEqual([{ ...consumer, projectId: 'a' }]);
		expect(context(result).required).toEqual([{ ...provider, projectId: 'a' }]);
		expect(
			result.instances
				.filter((row) => row.componentId === 'unrelated')
				.every((row) => row.action === 'none'),
		).toBe(true);
	});

	it('composes a missing required provider even when the requested override is already Enabled', () => {
		const input = snapshot();
		input.overrides.find((row) => row.componentId === 'consumer' && row.projectId === 'a')!.choice =
			'enabled';
		const result = planner(input).preview(projectRequest());
		expect(result.changes).toEqual([
			change(provider, 'a', 'inherit', 'enabled', 'required-provider'),
		]);
		expect(context(result)).toMatchObject({ before: 'enabled', effective: 'enabled' });
		expect(result.starts).toHaveLength(4);
	});

	it('does not enable an optional provider or require dependency consent', () => {
		const input = snapshot(
			catalog([
				declaration(provider),
				declaration(consumer, 'project', [dependency(provider, true)]),
			]),
		);
		const result = planner(input).preview(projectRequest());
		expect(result.changes).toEqual([change(consumer, 'a', 'inherit', 'enabled')]);
		expect(result.requiresConsent).toBe(false);
		expect(result.starts.map((row) => row.componentId)).toEqual(['consumer', 'consumer']);
	});

	it('exposes the wider application choice and all inheriting contexts of an application provider', () => {
		const result = planner(snapshot(graph(true))).preview(projectRequest());
		expect(result.changes).toEqual(
			expect.arrayContaining([
				change(consumer, 'a', 'inherit', 'enabled'),
				change(provider, null, 'disabled', 'enabled', 'required-provider'),
			]),
		);
		expect(context(result, provider, null)).toMatchObject({
			projectChoice: null,
			before: 'disabled',
			effective: 'enabled',
		});
		expect(result.starts).toHaveLength(4);
		for (const windowId of ['w1', 'w2']) {
			const rows = result.starts.filter((row) => row.windowId === windowId);
			expect(rows.map((row) => row.componentId)).toEqual(['provider', 'consumer']);
		}
	});

	it('includes unopened inheriting registrations in a default change but excludes explicit root overrides', () => {
		const input = snapshot();
		input.overrides.find((row) => row.componentId === 'consumer' && row.projectId === 'b')!.choice =
			'disabled';
		const result = planner(input).preview({
			kind: 'application-choice',
			component: consumer,
			choice: 'enabled',
		});
		expect(context(result, consumer, 'closed')).toMatchObject({
			before: 'disabled',
			effective: 'enabled',
			projectChoice: 'inherit',
		});
		expect(context(result, consumer, 'b').effective).toBe('disabled');
		expect(context(result, provider, 'b').effective).toBe('disabled');
		expect(result.changes.some((row) => row.projectId === 'b')).toBe(false);
		expect(result.starts.every((row) => row.projectId === 'a')).toBe(true);
		expect(result.starts).toHaveLength(4);
	});

	it('treats Inherit as a raw override change and composes providers only when inherited intent is enabled', () => {
		const input = snapshot();
		input.applications.find((row) => row.componentId === 'consumer')!.choice = 'enabled';
		input.overrides.find((row) => row.componentId === 'consumer' && row.projectId === 'a')!.choice =
			'disabled';
		const result = planner(input).preview(projectRequest(consumer, 'a', 'inherit'));
		expect(result.changes).toEqual(
			expect.arrayContaining([
				change(consumer, 'a', 'disabled', 'inherit'),
				change(provider, 'a', 'inherit', 'enabled', 'required-provider'),
			]),
		);
		expect(context(result)).toMatchObject({
			projectChoice: 'inherit',
			before: 'disabled',
			effective: 'enabled',
		});
		input.applications.find((row) => row.componentId === 'consumer')!.choice = 'disabled';
		const disabled = planner(input).preview(projectRequest(consumer, 'a', 'inherit'));
		expect(disabled.changes).toEqual([change(consumer, 'a', 'disabled', 'inherit')]);
		expect(disabled.starts).toEqual([]);
	});

	it('never uses manifest defaults for unconfigured application choices', () => {
		const input = snapshot(graph(), 'unconfigured');
		expect(input.catalog.components.every((row) => row.defaultEnabled)).toBe(true);
		const result = planner(input).preview({ kind: 'recheck' });
		expect(result.changes).toEqual([]);
		expect(result.starts).toEqual([]);
		expect(context(result)).toMatchObject({ before: 'unconfigured', effective: 'unconfigured' });
		expect(codes(result)).toContain('unconfigured');
	});
});

describe('dependent impact and activation ordering', () => {
	it.each([true, false])(
		'preserves dependent choices and stops reverse-topologically across both windows (application provider: %s)',
		(applicationProvider) => {
			const input = snapshot(graph(applicationProvider), 'enabled');
			activateAll(input);
			const request = applicationProvider
				? { kind: 'application-choice', component: provider, choice: 'disabled' }
				: projectRequest(provider, 'a', 'disabled');
			const result = planner(input).preview(request);
			const projectId = applicationProvider ? null : 'a';
			const before = applicationProvider ? 'enabled' : 'inherit';
			expect(result.changes).toEqual([change(provider, projectId, before, 'disabled')]);
			expect(result.requiresConsent).toBe(true);
			expect(result.starts).toEqual([]);
			expect(result.stops).toHaveLength(applicationProvider ? 10 : 6);
			for (const windowId of ['w1', 'w2']) {
				const rows = result.stops.filter((row) => row.windowId === windowId);
				const keys = rows.map(instanceKey);
				for (const project of applicationProvider ? ['a', 'b'] : ['a']) {
					const leafIndex = keys.indexOf(instanceKey(instance(input, leaf, windowId, project)));
					const consumerIndex = keys.indexOf(
						instanceKey(instance(input, consumer, windowId, project)),
					);
					const providerIndex = keys.indexOf(
						instanceKey(instance(input, provider, windowId, projectId)),
					);
					expect(leafIndex).toBeLessThan(consumerIndex);
					expect(consumerIndex).toBeLessThan(providerIndex);
					expect(context(result, consumer, project)).toMatchObject({
						effective: 'enabled',
						projectChoice: 'inherit',
					});
				}
			}
			expect(
				result.instances
					.filter((row) => row.componentId === 'unrelated')
					.every((row) => row.action === 'none'),
			).toBe(true);
			if (!applicationProvider) {
				expect(result.stops.every((row) => row.projectId === 'a')).toBe(true);
			}
			expect(codes(result, consumer, 'a')).toContain('required-provider');
		},
	);

	it('does not activate unrelated idle enabled components during an explicit change', () => {
		const input = snapshot();
		input.applications.find((row) => row.componentId === 'unrelated')!.choice = 'enabled';
		const result = planner(input).preview(projectRequest());
		expect(result.starts.some((row) => row.componentId === 'unrelated')).toBe(false);
		expect(
			result.instances
				.filter((row) => row.componentId === 'unrelated')
				.every((row) => row.action === 'none'),
		).toBe(true);
	});

	it('does not reconcile other projects through an unchanged healthy application requirement', () => {
		const input = snapshot(graph(true), 'enabled');
		for (const row of input.instances) {
			if (row.componentId === 'provider') {
				row.status = 'active';
				row.activationId = `activation-${instanceKey(row)}`;
				row.history.setup = 'succeeded';
			}
		}
		input.overrides.find((row) => row.componentId === 'consumer' && row.projectId === 'a')!.choice =
			'disabled';
		const result = planner(input).preview(projectRequest());
		expect(result.changes).toEqual([change(consumer, 'a', 'disabled', 'enabled')]);
		expect(result.starts).toHaveLength(4);
		expect(result.starts.every((row) => row.projectId === 'a')).toBe(true);
		expect(
			result.instances.filter((row) => row.projectId === 'b').every((row) => row.action === 'none'),
		).toBe(true);
		expect(result.stops).toEqual([]);
		expect(result.requiresConsent).toBe(false);
	});

	it.each(['a', 'closed'])(
		'selects unchanged application requirements only in windows opening the requested project %s',
		(projectId) => {
			const source = catalog([
				declaration(provider, 'application'),
				declaration(consumer, 'project', [dependency(provider)]),
			]);
			const input = snapshot(source, 'enabled');
			for (const window of input.windows) {
				window.openings = window.openings.filter(
					(opening) => opening.projectId === (window.id === 'w1' ? 'a' : 'b'),
				);
			}
			input.instances = input.instances.filter(
				(row) => row.projectId === null || row.projectId === (row.windowId === 'w1' ? 'a' : 'b'),
			);
			input.applications.find((row) => row.componentId === 'consumer')!.choice = 'disabled';
			const active = input.instances.find(
				(row) => row.componentId === 'provider' && row.windowId === 'w1',
			)!;
			active.status = 'active';
			active.activationId = 'healthy-provider-w1';
			active.history.setup = 'succeeded';
			const result = planner(input).preview(projectRequest(consumer, projectId));
			expect(result.changes).toEqual([change(consumer, projectId, 'inherit', 'enabled')]);
			expect(result.starts).toEqual(projectId === 'a' ? [target(instance(input))] : []);
			expect(
				result.instances
					.filter((row) => row.windowId === 'w2')
					.every((row) => row.action === 'none'),
			).toBe(true);
			expect(result.stops).toEqual([]);
			expect(result.requiresConsent).toBe(false);
		},
	);

	it('closes stops over active dependents of requirements discovered during recovery', () => {
		const source = catalog([
			declaration(provider),
			declaration(optional),
			declaration(consumer, 'project', [dependency(provider), dependency(optional)]),
			declaration(leaf, 'project', [dependency(optional)]),
		]);
		const input = snapshot(source, 'enabled');
		input.applications.find((row) => row.componentId === 'provider')!.choice = 'disabled';
		input.prerequisites.find(
			(row) => row.componentId === 'optional' && row.projectId === 'a',
		)!.blockers = ['permission'];
		for (const row of input.instances) {
			if (row.componentId === 'optional' || row.componentId === 'leaf') {
				row.status = 'active';
				row.activationId = `activation-${instanceKey(row)}`;
				row.history.setup = 'succeeded';
			}
		}
		const result = planner(input).preview(projectRequest(provider));
		expect(result.changes).toEqual([change(provider, 'a', 'inherit', 'enabled')]);
		expect(result.starts).toHaveLength(2);
		expect(
			result.starts.every((row) => row.componentId === 'provider' && row.projectId === 'a'),
		).toBe(true);
		expect(result.stops).toHaveLength(4);
		for (const windowId of ['w1', 'w2']) {
			const stops = result.stops.filter((row) => row.windowId === windowId);
			expect(stops).toEqual([
				target(instance(input, leaf, windowId)),
				target(instance(input, optional, windowId)),
			]);
		}
		expect(
			result.instances.filter((row) => row.projectId === 'b').every((row) => row.action === 'none'),
		).toBe(true);
		expect(result.requiresConsent).toBe(true);
	});

	it('retains enabled intent behind distinct prerequisite gates and propagates a provider blocker', () => {
		const input = snapshot();
		input.prerequisites.find(
			(row) => row.componentId === 'provider' && row.projectId === 'a',
		)!.blockers = ['scope-review', 'permission', 'entry-unavailable'];
		const result = planner(input).preview(projectRequest());
		expect(context(result, provider).effective).toBe('enabled');
		expect(codes(result, provider)).toEqual(
			expect.arrayContaining(['scope-review', 'permission', 'entry-unavailable']),
		);
		expect(context(result).blockers).toContainEqual({
			code: 'required-provider',
			provider: { ...provider, projectId: 'a' },
		});
		expect(result.starts).toEqual([]);
	});

	it('uses static incompatibility from resolution without proposing an incompatible provider enablement', () => {
		const source = structuredClone(
			catalog([declaration(provider), declaration(consumer, 'project', [dependency(provider)])]),
		) as Mutable<ManifestRuntimeCatalog>;
		const resolved = source.resolution.components.find((row) => row.componentId === 'consumer')!;
		resolved.blockers = [{ code: 'required-dependency', alias: 'provider' }];
		resolved.dependencies[0].issues = [{ code: 'version-mismatch' }];
		source.resolution.requiredOrder = [provider];
		const result = planner(snapshot(source)).preview(projectRequest());
		expect(result.changes).toEqual([change(consumer, 'a', 'inherit', 'enabled')]);
		expect(codes(result)).toContain('static');
		expect(result.starts).toEqual([]);
	});

	it('blocks a required cycle before any start', () => {
		const source = structuredClone(
			catalog([
				declaration(provider, 'project', [dependency(consumer)]),
				declaration(consumer, 'project', [dependency(provider)]),
			]),
		) as Mutable<ManifestRuntimeCatalog>;
		source.resolution.requiredCycles = [[provider, consumer]];
		source.resolution.requiredOrder = [];
		for (const row of source.resolution.components) {
			row.blockers = [{ code: 'required-cycle', cycleIndex: 0 }];
		}
		const result = planner(snapshot(source, 'enabled')).preview({ kind: 'recheck' });
		expect(result.changes).toEqual([]);
		expect(result.starts).toEqual([]);
		expect(codes(result, provider)).toContain('static');
		expect(codes(result)).toContain('static');
	});
});

describe('required publication observations', () => {
	function publicationLoss(applicationProvider = false): Input {
		const input = snapshot(graph(applicationProvider), 'enabled');
		activateAll(input);
		const providerProject = applicationProvider ? null : 'a';
		const activeProvider = instance(input, provider, 'w1', providerProject);
		const consumerRow = input.instances.find(
			(row) => instanceKey(row) === instanceKey(instance(input)),
		)!;
		consumerRow.unavailableRequiredPublications = [
			{ alias: 'provider', activationId: activeProvider.activationId! },
		];
		return input;
	}

	it.each([false, true])(
		'stops only consumers and dependents of publication loss (application provider: %s)',
		(applicationProvider) => {
			const input = publicationLoss(applicationProvider);
			const result = planner(input).preview({ kind: 'recheck' });
			const consumerRow = result.instances.find(
				(row) => instanceKey(row) === instanceKey(instance(input)),
			)!;
			expect(consumerRow.blockers).toEqual([
				{
					code: 'required-publication',
					alias: 'provider',
					provider: { ...provider, projectId: applicationProvider ? null : 'a' },
				},
			]);
			expect(result.stops).toEqual([target(instance(input, leaf)), target(instance(input))]);
			expect(result.starts).toEqual([]);
			expect(context(result).blockers).toEqual([]);
			const dependent = result.instances.find(
				(row) => instanceKey(row) === instanceKey(instance(input, leaf)),
			)!;
			expect(dependent.blockers).toEqual([
				{
					code: 'required-provider',
					provider: { ...consumer, projectId: 'a' },
				},
			]);
			const otherWindow = result.instances.filter((row) => row.windowId === 'w2');
			expect(otherWindow.every((row) => row.blockers.length === 0 && row.action === 'none')).toBe(
				true,
			);
		},
	);

	it('cannot bypass missing publication with Retry or restart its healthy provider', () => {
		const input = publicationLoss();
		const consumerRow = input.instances.find(
			(row) => instanceKey(row) === instanceKey(instance(input)),
		)!;
		consumerRow.status = 'inactive';
		consumerRow.activationId = null;
		consumerRow.history = { blocked: true, setup: 'failed' };
		input.retryPolicy = 'manual';
		const result = planner(input).preview({ kind: 'retry', instance: target(consumerRow) });
		expect(result.starts).toEqual([]);
		expect(result.stops).toEqual([]);
		const retried = result.instances.find((row) => instanceKey(row) === instanceKey(consumerRow))!;
		expect(retried.blockers.map((row) => row.code)).toEqual(['required-publication']);
	});

	it.each(['inactive', 'failed'] as const)(
		'allows provider-first cold recovery without a publication observation for %s providers',
		(status) => {
			const input = snapshot(graph(), 'enabled');
			for (const row of input.instances) {
				row.status = status;
			}
			const result = planner(input).preview(projectRequest(leaf));
			expect(result.starts).toEqual([
				target(instance(input, provider)),
				target(instance(input)),
				target(instance(input, provider, 'w2')),
				target(instance(input, consumer, 'w2')),
				target(instance(input, leaf)),
				target(instance(input, leaf, 'w2')),
			]);
			expect(
				result.instances.every(
					(row) => !row.blockers.some((blocker) => blocker.code === 'required-publication'),
				),
			).toBe(true);
		},
	);

	it('rejects stale provider activations and observations borrowed from another window or opening', () => {
		for (const activationId of [
			'ended-activation',
			instance(publicationLoss(), provider, 'w2').activationId!,
			instance(publicationLoss(), provider, 'w1', 'b').activationId!,
		]) {
			const input = publicationLoss();
			const consumerRow = input.instances.find(
				(row) => row.unavailableRequiredPublications.length !== 0,
			)!;
			consumerRow.unavailableRequiredPublications[0].activationId = activationId;
			expect(() => planner(input)).toThrow('exact active provider activation');
		}
	});

	it.each(['inactive', 'failed'] as const)(
		'rejects publication absence attributed to an %s provider',
		(status) => {
			const input = publicationLoss();
			const providerRow = input.instances.find(
				(row) => instanceKey(row) === instanceKey(instance(input, provider)),
			)!;
			providerRow.status = status;
			providerRow.activationId = null;
			expect(() => planner(input)).toThrow('exact active provider activation');
		},
	);

	it('rejects optional, unknown, duplicate and statically invalid publication aliases', () => {
		const optionalCatalog = catalog([
			declaration(provider),
			declaration(consumer, 'project', [dependency(provider, true)]),
		]);
		const optionalInput = snapshot(optionalCatalog, 'enabled');
		activateAll(optionalInput);
		const optionalConsumer = optionalInput.instances.find((row) => row.componentId === 'consumer')!;
		optionalConsumer.unavailableRequiredPublications = [
			{ alias: 'provider', activationId: instance(optionalInput, provider).activationId! },
		];
		expect(() => planner(optionalInput)).toThrow('required dependency alias');
		const unknown = publicationLoss();
		unknown.instances.find(
			(row) => row.unavailableRequiredPublications.length !== 0,
		)!.unavailableRequiredPublications[0].alias = 'unknown';
		expect(() => planner(unknown)).toThrow('required dependency alias');
		const duplicate = publicationLoss();
		const publications = duplicate.instances.find(
			(row) => row.unavailableRequiredPublications.length !== 0,
		)!.unavailableRequiredPublications;
		publications.push({ ...publications[0] });
		expect(() => planner(duplicate)).toThrow('duplicate record');
		const incompatible = publicationLoss();
		const resolution = incompatible.catalog.resolution.components.find(
			(row) => row.componentId === 'consumer',
		)!;
		resolution.dependencies[0].issues = [{ code: 'provider-blocked' }];
		expect(() => planner(incompatible)).toThrow();
	});

	it('copies and freezes publication entries and includes them in planning-fact comparison', () => {
		const input = publicationLoss();
		const owner = planner(input);
		const reviewed = owner.preview({ kind: 'recheck' });
		const captured = owner.snapshot.instances.find(
			(row) => row.unavailableRequiredPublications.length !== 0,
		)!;
		const original = input.instances.find(
			(row) => row.unavailableRequiredPublications.length !== 0,
		)!;
		expect(captured.unavailableRequiredPublications).not.toBe(
			original.unavailableRequiredPublications,
		);
		expect(captured.unavailableRequiredPublications[0]).not.toBe(
			original.unavailableRequiredPublications[0],
		);
		assertFrozen(captured.unavailableRequiredPublications);
		original.unavailableRequiredPublications = [];
		expect(captured.unavailableRequiredPublications).toHaveLength(1);
		expect(() => owner.compare(reviewed, planner(input))).toThrow('Inconsistent planning facts');
		input.source.revision++;
		expect(owner.compare(reviewed, planner(input)).status).toBe('review-required');
	});
});

describe('Retry and automatic prerequisite recheck', () => {
	it('retries exactly one opening and its required provider closure without choice changes', () => {
		const input = snapshot(graph(), 'enabled');
		input.retryPolicy = 'manual';
		for (const row of input.instances) {
			row.history.blocked = true;
			if (row.componentId === 'provider') {
				row.status = 'failed';
				row.history.setup = 'failed';
			}
		}
		const requested = target(instance(input));
		const result = planner(input).preview({ kind: 'retry', instance: requested });
		expect(result.changes).toEqual([]);
		expect(result.starts).toEqual([target(instance(input, provider)), requested]);
		expect(result.stops).toEqual([]);
		const other = result.instances.find(
			(row) => row.componentId === 'provider' && row.windowId === 'w2' && row.projectId === 'a',
		)!;
		expect(other.action).toBe('none');
		expect(other.blockers).toContainEqual({ code: 'activation-failed' });
	});

	it('does not bypass disabled provider intent during Retry', () => {
		const input = snapshot(graph(), 'enabled');
		input.applications.find((row) => row.componentId === 'provider')!.choice = 'disabled';
		const result = planner(input).preview({ kind: 'retry', instance: target(instance(input)) });
		expect(result.changes).toEqual([]);
		expect(result.starts).toEqual([]);
		expect(context(result, provider).effective).toBe('disabled');
		const row = result.instances.find(
			(candidate) => instanceKey(candidate) === instanceKey(instance(input)),
		)!;
		expect(row.blockers).toContainEqual({
			code: 'required-provider',
			provider: { ...provider, projectId: 'a' },
		});
	});

	it.each(['automatic', 'manual'] as const)(
		'never automatically retries setup exceptions under %s policy',
		(policy) => {
			const input = snapshot(graph(), 'enabled');
			input.retryPolicy = policy;
			const failed = instance(input, provider) as Mutable<ReturnType<typeof instance>>;
			failed.status = 'failed';
			failed.history.setup = 'failed';
			const result = planner(input).preview({ kind: 'recheck' });
			expect(result.changes).toEqual([]);
			const providerRow = result.instances.find((row) => instanceKey(row) === instanceKey(failed))!;
			expect(providerRow.action).toBe('none');
			expect(providerRow.blockers).toContainEqual({ code: 'activation-failed' });
			const consumerRow = result.instances.find(
				(row) => instanceKey(row) === instanceKey(instance(input)),
			)!;
			expect(consumerRow.action).toBe('none');
			expect(consumerRow.blockers).toContainEqual({
				code: 'required-provider',
				provider: { ...provider, projectId: 'a' },
			});
			expect(consumerRow.blockers).not.toContainEqual({ code: 'activation-failed' });
		},
	);

	it('automatically rechecks resolved prerequisite blockage but requires Retry in manual mode', () => {
		const input = snapshot(catalog([declaration(provider)]), 'enabled');
		for (const row of input.instances) {
			row.history.blocked = true;
		}
		const automatic = planner(input).preview({ kind: 'recheck' });
		expect(automatic.changes).toEqual([]);
		expect(automatic.starts).toHaveLength(4);
		input.retryPolicy = 'manual';
		const manual = planner(input).preview({ kind: 'recheck' });
		expect(manual.changes).toEqual([]);
		expect(manual.starts).toEqual([]);
		expect(
			manual.instances.every((row) =>
				row.blockers.some((blocker) => blocker.code === 'manual-retry'),
			),
		).toBe(true);
	});

	it('does not restart a healthy active provider during Retry of its failed consumer', () => {
		const input = snapshot(graph(), 'enabled');
		activateAll(input);
		const failed = instance(input) as Mutable<ReturnType<typeof instance>>;
		failed.status = 'failed';
		failed.activationId = null;
		failed.history.setup = 'failed';
		const owner = planner(input);
		const automatic = owner.preview({ kind: 'recheck' });
		const failedRow = automatic.instances.find((row) => instanceKey(row) === instanceKey(failed))!;
		expect(failedRow.blockers).toContainEqual({ code: 'activation-failed' });
		const result = owner.preview({ kind: 'retry', instance: target(failed) });
		expect(result.changes).toEqual([]);
		expect(result.starts).toEqual([target(failed)]);
		expect(result.stops).toEqual([]);
		const providerRow = result.instances.find(
			(row) => instanceKey(row) === instanceKey(instance(input, provider)),
		)!;
		expect(providerRow.action).toBe('none');
	});

	it('cannot clear scope, permission or entry gates by requesting Retry', () => {
		const input = snapshot(graph(), 'enabled');
		input.prerequisites.find(
			(row) => row.componentId === 'provider' && row.projectId === 'a',
		)!.blockers = ['scope-review', 'permission', 'entry-unavailable'];
		const result = planner(input).preview({ kind: 'retry', instance: target(instance(input)) });
		expect(result.changes).toEqual([]);
		expect(result.starts).toEqual([]);
		expect(codes(result, provider)).toEqual(
			expect.arrayContaining(['scope-review', 'permission', 'entry-unavailable']),
		);
	});

	it('keeps already active healthy instances unchanged when switching retry policy', () => {
		const input = snapshot(graph(), 'enabled');
		activateAll(input);
		input.retryPolicy = 'manual';
		const result = planner(input).preview({ kind: 'recheck' });
		expect(result.changes).toEqual([]);
		expect(result.starts).toEqual([]);
		expect(result.stops).toEqual([]);
		expect(result.instances.every((row) => row.action === 'none')).toBe(true);
	});
});

describe('review provenance, immutable copies and freshness', () => {
	it('captures immutable copies and neither mutates caller data nor grants execution authority', () => {
		const input = snapshot();
		const before = structuredClone(input);
		const owner = planner(input);
		const capturedBefore = structuredClone(owner.snapshot);
		const request = projectRequest();
		const result = owner.preview(request);
		expect(input).toEqual(before);
		expect(owner.snapshot.applications).toEqual(expect.arrayContaining(before.applications));
		expect(owner.snapshot).not.toBe(input);
		assertFrozen(owner.snapshot);
		assertFrozen(result);
		input.applications[0].choice = 'enabled';
		input.windows[0].name = 'Caller mutation';
		request.component = unrelated;
		expect(owner.snapshot).toEqual(capturedBefore);
		expect(result.request).toEqual(projectRequest());
		expect(owner.preview(projectRequest())).toEqual(result);
		expect(owner.compare(result, planner(before))).toMatchObject({
			status: 'unchanged',
			reason: 'same-input',
		});
	});

	it('rejects copied or fabricated previews and previews issued by another planner identity', () => {
		const input = snapshot();
		const owner = planner(input);
		const result = owner.preview(projectRequest());
		const current = planner(input);
		expect(() => owner.compare(structuredClone(result), current)).toThrow();
		expect(() => owner.compare({ ...result }, current)).toThrow();
		expect(() => current.compare(result, owner)).toThrow();
	});

	it.each(['association', 'revision'] as const)(
		'requires review for a changed %s even if values changed away and back',
		(field) => {
			const input = snapshot();
			const owner = planner(input);
			const result = owner.preview(projectRequest());
			if (field === 'association') {
				input.source.association = 'replacement-source';
			} else {
				input.source.revision += 2;
			}
			const current = planner(input);
			const comparison = owner.compare(result, current);
			expect(comparison).toEqual({
				status: 'review-required',
				reason: `${field}-changed`,
				preview: current.preview(projectRequest()),
			});
		},
	);

	it('rejects older revisions of the same association', () => {
		const input = snapshot();
		const owner = planner(input);
		const result = owner.preview(projectRequest());
		input.source.revision--;
		expect(() => owner.compare(result, planner(input))).toThrow();
	});

	const factChanges: [string, (input: Input) => void][] = [
		[
			'saved choice',
			(input) => {
				input.applications[0].choice = 'enabled';
			},
		],
		[
			'project override',
			(input) => {
				input.overrides[0].choice = 'disabled';
			},
		],
		[
			'prerequisite coverage',
			(input) => {
				input.prerequisites[0].blockers = ['permission'];
			},
		],
		[
			'scope review',
			(input) => {
				input.prerequisites[0].blockers = ['scope-review'];
			},
		],
		[
			'retry policy',
			(input) => {
				input.retryPolicy = 'manual';
			},
		],
		[
			'runtime impact',
			(input) => {
				activateAll(input);
			},
		],
		[
			'setup history',
			(input) => {
				input.instances[0].history.setup = 'failed';
			},
		],
		[
			'fingerprint',
			(input) => {
				input.artifacts[0].fingerprint = 'b'.repeat(64);
				input.catalog.fingerprints[0].sha256 = 'b'.repeat(64);
			},
		],
		[
			'artifact identity',
			(input) => {
				input.artifacts[0].artifactId = 'replacement-artifact';
			},
		],
		[
			'full release version',
			(input) => {
				input.artifacts[0].version = '1.0.0+replacement';
				input.catalog.packages[0].version = '1.0.0+replacement';
			},
		],
		[
			'declaration',
			(input) => {
				input.catalog.components[0].defaultEnabled = false;
			},
		],
	];
	it.each(factChanges)('rejects changed %s under an unchanged source revision', (_name, mutate) => {
		const input = snapshot();
		const owner = planner(input);
		const reviewed = owner.preview(projectRequest());
		mutate(input);
		const current = planner(input);
		expect(() => owner.compare(reviewed, current)).toThrow();
	});

	it('requires fresh review when an opening closes and never retargets its instance to another opening', () => {
		const input = snapshot();
		const owner = planner(input);
		const reviewed = owner.preview(projectRequest());
		input.windows[0].openings = input.windows[0].openings.filter((row) => row.projectId !== 'a');
		input.instances = input.instances.filter((row) => row.openingId !== 'w1-a');
		expect(() => owner.compare(reviewed, planner(input))).toThrow();
		input.source.revision++;
		const comparison = owner.compare(reviewed, planner(input));
		expect(comparison.status).toBe('review-required');
		expect(comparison.preview.starts).toHaveLength(2);
		expect(
			comparison.preview.starts.every((row) => row.windowId === 'w2' && row.projectId === 'a'),
		).toBe(true);
	});

	it('allows label-only changes while retaining registration/opening identity', () => {
		const input = snapshot();
		const owner = planner(input);
		const result = owner.preview(projectRequest());
		input.projects[0].name = 'Renamed project';
		input.windows[0].name = 'Renamed window';
		input.catalog.packages[0].displayName = 'Renamed package';
		input.catalog.packages[0].description = 'New description';
		input.catalog.components[0].displayName = 'Renamed provider';
		input.catalog.components[0].description = 'New description';
		const comparison = owner.compare(result, planner(input));
		expect(comparison.status).toBe('unchanged');
		expect(comparison.reason).toBe('same-input');
		expect(comparison.preview.starts.map(instanceKey)).toEqual(result.starts.map(instanceKey));
	});
});
