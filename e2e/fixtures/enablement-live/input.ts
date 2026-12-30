import type { EnablementSnapshot } from '$lib/plugins/enablement/planner/model';
import type { ManifestRuntimeComponent } from '$lib/plugins/manifest/manifest-runtime-catalog';

export const caseId = 'enablement-live-browser-v1';
export const identity = (componentId: string) => ({
	packageId: '@fixture/live-browser',
	componentId,
});

/** Synthetic declarations allow real workspace contributions without altering the Rust catalog. */
export function input(): EnablementSnapshot {
	const components: ManifestRuntimeComponent[] = [
		'provider',
		'consumer',
		'optional',
		'independent',
	].map((componentId) => ({
		...identity(componentId),
		displayName: componentId,
		description: 'Trusted browser fixture component',
		scope: componentId === 'provider' ? 'application' : 'project',
		entry: 'fixture-entry.js',
		styles: [],
		runtimeProfile: 'fixture-v1',
		defaultEnabled: false,
		capabilities:
			componentId === 'independent' ? ['contributions.view', 'contributions.toolbar'] : [],
		permissions: [],
		provides: componentId === 'provider' ? [{ id: 'fixture/value', major: 1 }] : [],
		commands: [],
		dependencies:
			componentId === 'consumer' || componentId === 'optional'
				? [
						{
							alias: 'provider',
							provider: identity('provider'),
							version: null,
							optional: componentId === 'optional',
							binding: 'instance',
							apis: [{ id: 'fixture/value', major: 1 }],
							commands: [],
						},
					]
				: [],
	}));
	const projects = ['a', 'b', 'unopened'].map((id) => ({ id, name: id }));
	const contexts = components.flatMap((component) => {
		const projectIds =
			component.scope === 'application' ? [null] : projects.map((project) => project.id);
		return projectIds.map((projectId) => ({ ...identity(component.componentId), projectId }));
	});
	return {
		complete: true,
		source: { association: caseId, revision: 0 },
		catalog: {
			schemaVersion: 1,
			caseId,
			supportedProfiles: ['fixture-v1'],
			fingerprints: [{ packageId: identity('').packageId, sha256: 'a'.repeat(64) }],
			packages: [
				{
					packageId: identity('').packageId,
					version: '1.0.0',
					displayName: 'Live browser fixture',
					description: 'Synthetic graph; no native runtime',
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
				requiredOrder: components.map((component) => identity(component.componentId)),
				requiredCycles: [],
			},
		},
		artifacts: [
			{
				packageId: identity('').packageId,
				artifactId: 'browser-artifact',
				version: '1.0.0',
				fingerprint: 'a'.repeat(64),
			},
		],
		projects,
		windows: [],
		instances: [],
		applications: components.map((component) => ({
			...identity(component.componentId),
			choice: component.componentId === 'independent' ? 'enabled' : 'disabled',
		})),
		overrides: contexts
			.filter((context) => context.projectId !== null)
			.map((context) => ({ ...context, projectId: context.projectId!, choice: 'inherit' })),
		prerequisites: contexts.map((context) => ({ ...context, blockers: [] })),
		retryPolicy: 'automatic',
	};
}
