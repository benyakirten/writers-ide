// Shared JSON inputs for the independent TypeScript and native implementations.
export const identity = (componentId) => ({ packageId: '@fixture/planner', componentId });
export const target = (row) => ({
	packageId: row.packageId,
	componentId: row.componentId,
	projectId: row.projectId,
	windowId: row.windowId,
	openingId: row.openingId,
});
export function dependency(componentId, optional = false) {
	return {
		alias: componentId,
		provider: identity(componentId),
		version: null,
		optional,
		binding: 'instance',
		apis: [],
		commands: [],
	};
}
export function declaration(componentId, scope = 'project', dependencies = []) {
	return {
		...identity(componentId),
		displayName: componentId,
		description: `Test declaration for ${componentId}.`,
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
export function catalog(components) {
	const resolution = components.map((component) => ({
		...identity(component.componentId),
		blockers: [],
		dependencies: component.dependencies.map((edge) => {
			const provider = components.find((row) => row.componentId === edge.provider.componentId);
			return {
				alias: edge.alias,
				binding: provider?.scope === 'application' ? 'same-window' : 'same-project-opening',
				issues: [],
			};
		}),
	}));
	return {
		schemaVersion: 1,
		caseId: 'enablement-parity-v1',
		supportedProfiles: ['fixture-v1'],
		fingerprints: [{ packageId: '@fixture/planner', sha256: 'a'.repeat(64) }],
		packages: [
			{
				packageId: '@fixture/planner',
				version: '1.0.0',
				displayName: 'Planner fixture',
				description: 'Synthetic declarations for cross-language parity.',
			},
		],
		components,
		resolution: {
			components: resolution,
			requiredOrder: components.map((row) => identity(row.componentId)),
			requiredCycles: [],
		},
	};
}
export function graph(applicationProvider = false) {
	return catalog([
		declaration('provider', applicationProvider ? 'application' : 'project'),
		declaration('consumer', 'project', [dependency('provider')]),
		declaration('leaf', 'project', [dependency('consumer')]),
		declaration('optional', 'project', [dependency('provider', true)]),
		declaration('unrelated'),
	]);
}
export function snapshot(source = graph(), choice = 'disabled') {
	const projects = ['a', 'b', 'closed'].map((id) => ({ id, name: `Project ${id}` }));
	const windows = ['w1', 'w2'].map((id) => ({
		id,
		name: `Window ${id}`,
		openings: ['a', 'b'].map((projectId) => ({ id: `${id}-${projectId}`, projectId })),
	}));
	const contexts = source.components.flatMap((component) => {
		const projectIds = component.scope === 'application' ? [null] : projects.map((row) => row.id);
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
				status: 'inactive',
				activationId: null,
				unavailableRequiredPublications: [],
				history: { blocked: false, setup: 'not-run' },
			}));
		}),
	);
	return structuredClone({
		complete: true,
		source: { association: 'fixture-source', revision: 10 },
		catalog: source,
		artifacts: source.packages.map((row, index) => ({
			packageId: row.packageId,
			artifactId: `artifact-${index}`,
			version: row.version,
			fingerprint: source.fingerprints.find((f) => f.packageId === row.packageId).sha256,
		})),
		projects,
		windows,
		applications: source.components.map((row) => ({
			packageId: row.packageId,
			componentId: row.componentId,
			choice,
		})),
		overrides: contexts
			.filter((row) => row.projectId !== null)
			.map((row) => ({ ...row, choice: 'inherit' })),
		prerequisites: contexts.map((row) => ({ ...row, blockers: [] })),
		instances,
		retryPolicy: 'automatic',
	});
}
export function active(input) {
	for (const [index, row] of input.instances.entries()) {
		row.status = 'active';
		row.activationId = `activation-${index}`;
		row.history.setup = 'succeeded';
	}
	return input;
}
export const application = (componentId, choice) => ({
	kind: 'application-choice',
	component: identity(componentId),
	choice,
});
export const project = (componentId, projectId, choice) => ({
	kind: 'project-choice',
	component: identity(componentId),
	projectId,
	choice,
});
export const recheck = { kind: 'recheck' };
export const retry = (row) => ({ kind: 'retry', instance: target(row) });

export function cases() {
	const result = [];
	function add(name, input, request) {
		result.push({ name, snapshot: input, request });
	}
	for (const appProvider of [false, true]) {
		for (const choice of ['disabled', 'unconfigured', 'enabled']) {
			const source = snapshot(graph(appProvider), choice);
			for (const request of [
				application('leaf', 'enabled'),
				application('provider', 'disabled'),
				project('consumer', 'a', 'enabled'),
				project('leaf', 'closed', 'enabled'),
				project('consumer', 'b', 'inherit'),
				recheck,
				retry(source.instances[2]),
			]) {
				add(`graph-${appProvider}-${choice}-${JSON.stringify(request)}`, source, request);
			}
		}
	}
	const cascade = active(snapshot(graph(), 'enabled'));
	add('dependent-first-cascade-preserves-choices', cascade, application('provider', 'disabled'));
	add('project-local-cascade', cascade, project('provider', 'a', 'disabled'));
	const inherited = snapshot(graph(), 'disabled');
	inherited.applications.find((v) => v.componentId === 'leaf').choice = 'enabled';
	inherited.overrides.find((v) => v.componentId === 'leaf' && v.projectId === 'a').choice =
		'disabled';
	add('inherit-enables-required-provider-overrides', inherited, project('leaf', 'a', 'inherit'));
	add('explicit-disabled-root-precedence', inherited, application('leaf', 'enabled'));
	const failures = snapshot(graph(true), 'enabled');
	for (const row of failures.instances) {
		row.history.setup = 'failed';
		row.status = 'failed';
	}
	add('no-automatic-setup-retry', failures, recheck);
	add(
		'exact-retry-provider-closure',
		failures,
		retry(failures.instances.find((v) => v.componentId === 'leaf')),
	);
	add('choice-does-not-retry-setup', failures, project('leaf', 'a', 'enabled'));
	const manual = snapshot(graph(true), 'enabled');
	manual.retryPolicy = 'manual';
	for (const row of manual.instances) {
		row.history.blocked = true;
	}
	add('manual-blockage', manual, recheck);
	add('manual-exact-retry', manual, retry(manual.instances.find((v) => v.componentId === 'leaf')));
	const gates = snapshot(graph(), 'enabled');
	gates.prerequisites.find((v) => v.componentId === 'provider' && v.projectId === 'a').blockers = [
		'scope-review',
		'permission',
		'entry-unavailable',
	];
	add('all-prerequisite-gates', gates, recheck);
	add(
		'retry-does-not-bypass-prerequisites',
		gates,
		retry(gates.instances.find((v) => v.componentId === 'leaf')),
	);
	const publication = active(snapshot(graph(true), 'enabled'));
	const provider = publication.instances.find(
		(v) => v.componentId === 'provider' && v.windowId === 'w1',
	);
	const consumer = publication.instances.find(
		(v) => v.componentId === 'consumer' && v.windowId === 'w1' && v.projectId === 'a',
	);
	consumer.unavailableRequiredPublications = [
		{ alias: 'provider', activationId: provider.activationId },
	];
	add('active-publication-loss', publication, recheck);
	add(
		'publication-loss-does-not-broaden-unrelated-request',
		publication,
		project('unrelated', 'b', 'enabled'),
	);
	add('retry-no-safety-stop', publication, retry(consumer));
	const safety = structuredClone(publication);
	safety.prerequisites.find((v) => v.componentId === 'provider').blockers = ['permission'];
	add(
		'provider-prerequisite-stop-closes-active-dependent-closure',
		safety,
		project('leaf', 'a', 'enabled'),
	);
	const staticCatalog = graph();
	staticCatalog.components.find((v) => v.componentId === 'provider').runtimeProfile = 'unsupported';
	staticCatalog.resolution.components.find((v) => v.componentId === 'provider').blockers = [
		{ code: 'unsupported-profile', profile: 'unsupported' },
	];
	staticCatalog.resolution.requiredOrder = staticCatalog.resolution.requiredOrder.filter(
		(v) => v.componentId !== 'provider',
	);
	add('static-blocker-and-propagation', snapshot(staticCatalog, 'enabled'), recheck);
	const cycle = catalog([
		declaration('provider', 'project', [dependency('consumer')]),
		declaration('consumer', 'project', [dependency('provider')]),
	]);
	cycle.resolution.requiredCycles = [[identity('provider'), identity('consumer')]];
	cycle.resolution.requiredOrder = [];
	for (const row of cycle.resolution.components) {
		row.blockers = [{ code: 'required-cycle', cycleIndex: 0 }];
	}
	add('reported-static-cycle', snapshot(cycle, 'enabled'), recheck);
	add(
		'static-cycle-choice-no-provider-edits',
		snapshot(cycle),
		project('consumer', 'a', 'enabled'),
	);
	const native = graph();
	native.components[0].permissions = [{ operation: 'project.files.read', resource: 'project' }];
	native.components[1].styles = ['style.css'];
	add('native-and-style-unavailable', snapshot(native, 'enabled'), recheck);
	const empty = snapshot(graph());
	empty.windows = [];
	empty.instances = [];
	add('no-live-windows-retains-unopened-contexts', empty, application('leaf', 'enabled'));
	const shuffled = structuredClone(cascade);
	for (const field of [
		'artifacts',
		'projects',
		'windows',
		'applications',
		'overrides',
		'prerequisites',
		'instances',
	]) {
		shuffled[field].reverse();
	}
	for (const window of shuffled.windows) {
		window.openings.reverse();
	}
	add('canonical-set-order', shuffled, application('provider', 'disabled'));
	return result;
}
