import {
	captureManifestRuntimeCatalog,
	type ManifestRuntimeComponent,
	type ManifestRuntimeIdentity,
} from './manifest-runtime-catalog';
import {
	ENABLEMENT_PLANNER_LIMITS as limits,
	componentKey,
	contextKey,
	instanceKey,
	freezePlanningData,
	type EnablementContextTarget,
	type EnablementInstanceTarget,
	type EnablementRequest,
	type EnablementSnapshot,
	type PlanningSnapshot,
	type PlanningCatalog,
	type PlanningFacts,
} from './enablement-planner-model';

const encoder = new TextEncoder();
const identityFields = ['packageId', 'componentId'];
const contextFields = [...identityFields, 'projectId'];
const instanceFields = [...contextFields, 'windowId', 'openingId'];
function fail(field: string): never {
	throw new Error(`Invalid enablement planner input: ${field}`);
}
// Descriptor inspection avoids ordinary accessors. It is not a sandbox for Proxy traps.
function object(value: unknown, fields: readonly string[]): Record<string, unknown> {
	if (
		value === null ||
		typeof value !== 'object' ||
		![Object.prototype, null].includes(Object.getPrototypeOf(value))
	) {
		fail('expected plain record');
	}
	const keys = Reflect.ownKeys(value);
	if (
		keys.length !== fields.length ||
		keys.some((key) => typeof key !== 'string' || !fields.includes(key))
	) {
		fail('unknown or missing field');
	}
	const result: Record<string, unknown> = Object.create(null);
	for (const field of fields) {
		const descriptor = Object.getOwnPropertyDescriptor(value, field);
		if (!descriptor || !('value' in descriptor)) {
			fail('missing or accessor field');
		}
		result[field] = descriptor.value;
	}
	return result;
}
function array<T>(value: unknown, max: number, read: (item: unknown) => T): T[] {
	if (!Array.isArray(value)) {
		fail('array type');
	}
	const length = Object.getOwnPropertyDescriptor(value, 'length')?.value;
	if (!Number.isSafeInteger(length) || length < 0 || length > max) {
		fail('array limit');
	}
	const keys = Reflect.ownKeys(value);
	if (keys.length !== length + 1) {
		fail('array fields');
	}
	const result: T[] = [];
	for (let index = 0; index < length; index++) {
		const descriptor = Object.getOwnPropertyDescriptor(value, String(index));
		if (!descriptor || !('value' in descriptor)) {
			fail('sparse or accessor array');
		}
		result.push(read(descriptor.value));
	}
	return result;
}
function text(value: unknown, max = 256): string {
	if (typeof value !== 'string' || value.trim().length === 0 || value.length > max) {
		fail('text type or limit');
	}
	if (encoder.encode(value).length > max || !value.isWellFormed()) {
		fail('text bytes or Unicode');
	}
	return value;
}
function choice<T extends string>(value: unknown, choices: readonly T[]): T {
	if (typeof value !== 'string' || !choices.includes(value as T)) {
		fail('enum');
	}
	return value as T;
}
function boolean(value: unknown): boolean {
	if (typeof value !== 'boolean') {
		fail('boolean');
	}
	return value;
}
function nullableId(value: unknown): string | null {
	return value === null ? null : text(value);
}
function sortedUnique<T>(values: T[], key: (value: T) => string): T[] {
	const keys = values.map(key);
	const unique = new Set(keys);
	if (unique.size !== values.length) {
		fail('duplicate record');
	}
	return values.sort((left, right) => {
		const a = key(left);
		const b = key(right);
		return a < b ? -1 : a > b ? 1 : 0;
	});
}
function coverage<T>(
	values: readonly T[],
	expected: ReadonlySet<string>,
	key: (value: T) => string,
): void {
	if (values.length !== expected.size || values.some((value) => !expected.has(key(value)))) {
		fail('incomplete or unknown coverage');
	}
}
function identity(row: Record<string, unknown>): ManifestRuntimeIdentity {
	return { packageId: text(row.packageId, 514), componentId: text(row.componentId) };
}
function context(row: Record<string, unknown>): EnablementContextTarget {
	return { ...identity(row), projectId: nullableId(row.projectId) };
}
function instance(row: Record<string, unknown>): EnablementInstanceTarget {
	return { ...context(row), windowId: text(row.windowId), openingId: nullableId(row.openingId) };
}
function named(value: unknown): { id: string; name: string } {
	const row = object(value, ['id', 'name']);
	return { id: text(row.id), name: text(row.name, 1024) };
}
function opening(value: unknown): { id: string; projectId: string } {
	const row = object(value, ['id', 'projectId']);
	return { id: text(row.id), projectId: text(row.projectId) };
}
function windowRecord(value: unknown): EnablementSnapshot['windows'][number] {
	const row = object(value, ['id', 'name', 'openings']);
	return {
		id: text(row.id),
		name: text(row.name, 1024),
		openings: sortedUnique(
			array(row.openings, limits.openingsPerWindow, opening),
			(value) => value.id,
		),
	};
}
function artifact(value: unknown): EnablementSnapshot['artifacts'][number] {
	const row = object(value, ['packageId', 'artifactId', 'version', 'fingerprint']);
	return {
		packageId: text(row.packageId, 514),
		artifactId: text(row.artifactId),
		version: text(row.version, 65_536),
		fingerprint: text(row.fingerprint, 64),
	};
}
function application(value: unknown): EnablementSnapshot['applications'][number] {
	const row = object(value, [...identityFields, 'choice']);
	return { ...identity(row), choice: choice(row.choice, ['enabled', 'disabled', 'unconfigured']) };
}
function override(value: unknown): EnablementSnapshot['overrides'][number] {
	const row = object(value, [...contextFields, 'choice']);
	return {
		...identity(row),
		projectId: text(row.projectId),
		choice: choice(row.choice, ['inherit', 'enabled', 'disabled']),
	};
}
function prerequisite(value: unknown): EnablementSnapshot['prerequisites'][number] {
	const row = object(value, [...contextFields, 'blockers']);
	const blockers = array(row.blockers, 3, (value) =>
		choice(value, ['scope-review', 'permission', 'entry-unavailable'] as const),
	);
	return { ...context(row), blockers: sortedUnique(blockers, (value) => value) };
}
function unavailablePublication(
	value: unknown,
): EnablementSnapshot['instances'][number]['unavailableRequiredPublications'][number] {
	const row = object(value, ['alias', 'activationId']);
	return { alias: text(row.alias), activationId: text(row.activationId) };
}
function observation(value: unknown): EnablementSnapshot['instances'][number] {
	const row = object(value, [
		...instanceFields,
		'status',
		'activationId',
		'unavailableRequiredPublications',
		'history',
	]);
	const history = object(row.history, ['blocked', 'setup']);
	const result: EnablementSnapshot['instances'][number] = {
		...instance(row),
		status: choice(row.status, ['inactive', 'active', 'failed']),
		activationId: nullableId(row.activationId),
		unavailableRequiredPublications: sortedUnique(
			array(row.unavailableRequiredPublications, 64, unavailablePublication),
			(value) => value.alias,
		),
		history: {
			blocked: boolean(history.blocked),
			setup: choice(history.setup, ['not-run', 'succeeded', 'failed']),
		},
	};
	if (result.status === 'active') {
		if (result.activationId === null || result.history.setup !== 'succeeded') {
			fail('active observation requires successful setup and activation identity');
		}
	} else if (result.activationId !== null) {
		fail('inactive observation cannot retain activation identity');
	}
	return result;
}

/** Captures test provenance and planning facts, not execution authority or native grants. */
export function captureEnablementSnapshot(
	input: unknown,
	expectedCaseId: string,
): EnablementSnapshot {
	const row = object(input, [
		'complete',
		'source',
		'catalog',
		'artifacts',
		'projects',
		'windows',
		'applications',
		'overrides',
		'prerequisites',
		'instances',
		'retryPolicy',
	]);
	if (row.complete !== true) {
		fail('complete snapshot required');
	}
	const source = object(row.source, ['association', 'revision']);
	if (
		typeof source.revision !== 'number' ||
		!Number.isSafeInteger(source.revision) ||
		source.revision < 0
	) {
		fail('source revision');
	}
	const catalog = captureManifestRuntimeCatalog(row.catalog, expectedCaseId);
	if (catalog.packages.length > limits.packages || catalog.components.length > limits.components) {
		fail('catalog limit');
	}
	const artifacts = sortedUnique(
		array(row.artifacts, limits.packages, artifact),
		(value) => value.packageId,
	);
	const result: EnablementSnapshot = {
		...capturePlanningFacts(
			{
				complete: row.complete,
				source: row.source,
				projects: row.projects,
				windows: row.windows,
				applications: row.applications,
				overrides: row.overrides,
				prerequisites: row.prerequisites,
				instances: row.instances,
				retryPolicy: row.retryPolicy,
			},
			catalog,
		),
		catalog,
		artifacts,
	};

	const packageIds = catalog.packages.map((value) => value.packageId);
	coverage(result.artifacts, new Set(packageIds), (value) => value.packageId);
	sortedUnique([...result.artifacts], (value) => value.artifactId);
	for (const item of result.artifacts) {
		const metadata = catalog.packages.find((value) => value.packageId === item.packageId);
		const fingerprint = catalog.fingerprints.find((value) => value.packageId === item.packageId);
		if (item.version !== metadata?.version || item.fingerprint !== fingerprint?.sha256) {
			fail('artifact version or fingerprint mismatch');
		}
	}
	return freezePlanningData(result);
}

/** Shared fact validation. Catalog capture is an independent source-specific boundary. */
export function capturePlanningFacts(input: unknown, catalog: PlanningCatalog): PlanningFacts {
	const row = object(input, [
		'complete',
		'source',
		'projects',
		'windows',
		'applications',
		'overrides',
		'prerequisites',
		'instances',
		'retryPolicy',
	]);
	if (row.complete !== true) {
		fail('complete snapshot required');
	}
	const source = object(row.source, ['association', 'revision']);
	if (
		typeof source.revision !== 'number' ||
		!Number.isSafeInteger(source.revision) ||
		source.revision < 0
	) {
		fail('source revision');
	}
	const result: PlanningFacts = {
		complete: true,
		source: { association: text(source.association), revision: source.revision },
		catalog,
		projects: sortedUnique(array(row.projects, limits.projects, named), (value) => value.id),
		windows: sortedUnique(array(row.windows, limits.windows, windowRecord), (value) => value.id),
		applications: sortedUnique(
			array(row.applications, limits.components, application),
			componentKey,
		),
		overrides: sortedUnique(
			array(row.overrides, limits.components * limits.projects, override),
			contextKey,
		),
		prerequisites: sortedUnique(
			array(row.prerequisites, limits.components * Math.max(1, limits.projects), prerequisite),
			contextKey,
		),
		instances: sortedUnique(
			array(row.instances, limits.windows * limits.slotsPerWindow, observation),
			instanceKey,
		),
		retryPolicy: choice(row.retryPolicy, ['automatic', 'manual']),
	};
	const projectIds = result.projects.map((value) => value.id);
	const projects = new Set(projectIds);
	const openingIds = new Set<string>();
	for (const window of result.windows) {
		const registrations = new Set<string>();
		for (const opening of window.openings) {
			if (
				!projects.has(opening.projectId) ||
				openingIds.has(opening.id) ||
				registrations.has(opening.projectId)
			) {
				fail('opening provenance or registration mapping');
			}
			openingIds.add(opening.id);
			registrations.add(opening.projectId);
		}
	}
	const declarations = catalog.components.map((value) => [componentKey(value), value] as const);
	const components = new Map(declarations);
	coverage(result.applications, new Set(components.keys()), componentKey);
	const contexts = new Set<string>();
	const overrides = new Set<string>();
	const instances = new Set<string>();
	for (const component of catalog.components) {
		if (component.scope === 'application') {
			contexts.add(contextKey({ ...component, projectId: null }));
		} else {
			for (const projectId of projects) {
				const key = contextKey({ ...component, projectId });
				contexts.add(key);
				overrides.add(key);
			}
		}
		for (const window of result.windows) {
			if (component.scope === 'application') {
				instances.add(
					instanceKey({ ...component, projectId: null, windowId: window.id, openingId: null }),
				);
			} else {
				for (const opening of window.openings) {
					instances.add(
						instanceKey({
							...component,
							projectId: opening.projectId,
							windowId: window.id,
							openingId: opening.id,
						}),
					);
				}
			}
		}
	}
	for (const item of result.overrides) {
		const component = components.get(componentKey(item));
		if (!component || !projects.has(item.projectId)) {
			fail('override component or registration');
		}
		if (component.scope === 'project') {
			overrides.delete(contextKey(item));
		}
	}
	if (overrides.size !== 0) {
		fail('explicit project override coverage');
	}
	coverage(result.prerequisites, contexts, contextKey);
	coverage(result.instances, instances, instanceKey);
	const observationEntries = result.instances.map((value) => [instanceKey(value), value] as const);
	const observations = new Map(observationEntries);
	for (const observed of result.instances) {
		const component = components.get(componentKey(observed))!;
		const resolved = catalog.resolution.components.find(
			(value) => componentKey(value) === componentKey(observed),
		)!;
		for (const publication of observed.unavailableRequiredPublications) {
			const edge = component.dependencies.find((value) => value.alias === publication.alias);
			const resolution = resolved.dependencies.find((value) => value.alias === publication.alias);
			if (
				!edge ||
				edge.optional ||
				!resolution ||
				resolution.issues.length !== 0 ||
				(resolution.binding !== 'same-window' && resolution.binding !== 'same-project-opening')
			) {
				fail('unavailable publication requires a resolved required dependency alias');
			}
			const sameWindow = resolution.binding === 'same-window';
			const provider = observations.get(
				instanceKey({
					...edge.provider,
					projectId: sameWindow ? null : observed.projectId,
					windowId: observed.windowId,
					openingId: sameWindow ? null : observed.openingId,
				}),
			);
			if (provider?.status !== 'active' || provider.activationId !== publication.activationId) {
				fail('unavailable publication requires the exact active provider activation');
			}
		}
	}
	for (const window of result.windows) {
		const slots = result.instances.filter((value) => value.windowId === window.id);
		if (slots.length > limits.slotsPerWindow) {
			fail('per-window slot limit');
		}
	}
	return freezePlanningData(result);
}

function selectedComponent(value: unknown, snapshot: PlanningSnapshot): ManifestRuntimeComponent {
	const row = object(value, identityFields);
	const target = identity(row);
	const key = componentKey(target);
	const component = snapshot.catalog.components.find((value) => componentKey(value) === key);
	if (!component) {
		fail('unknown request component');
	}
	return component;
}
/** Captures a request against an already captured snapshot. No callbacks are accepted. */
export function captureEnablementRequest(
	input: unknown,
	snapshot: PlanningSnapshot,
): EnablementRequest {
	// Inspect the discriminator without reading an accessor or accepting an arbitrary prototype.
	if (input === null || typeof input !== 'object') {
		fail('request record');
	}
	const discriminator = Object.getOwnPropertyDescriptor(input, 'kind');
	if (!discriminator || !('value' in discriminator)) {
		fail('request kind');
	}
	const kind = choice(discriminator.value, [
		'application-choice',
		'project-choice',
		'retry',
		'recheck',
	]);
	let result: EnablementRequest;
	if (kind === 'recheck') {
		object(input, ['kind']);
		result = { kind };
	} else if (kind === 'retry') {
		const row = object(input, ['kind', 'instance']);
		const target = instance(object(row.instance, instanceFields));
		const key = instanceKey(target);
		if (!snapshot.instances.some((value) => instanceKey(value) === key)) {
			fail('stale or unknown retry instance');
		}
		result = { kind, instance: target };
	} else {
		const fields =
			kind === 'application-choice'
				? ['kind', 'component', 'choice']
				: ['kind', 'component', 'projectId', 'choice'];
		const row = object(input, fields);
		const selected = selectedComponent(row.component, snapshot);
		const component = { packageId: selected.packageId, componentId: selected.componentId };
		if (kind === 'application-choice') {
			result = { kind, component, choice: choice(row.choice, ['enabled', 'disabled']) };
		} else {
			const projectId = text(row.projectId);
			if (
				selected.scope !== 'project' ||
				!snapshot.projects.some((value) => value.id === projectId)
			) {
				fail('project request scope or registration');
			}
			result = {
				kind,
				component,
				projectId,
				choice: choice(row.choice, ['inherit', 'enabled', 'disabled']),
			};
		}
	}
	return freezePlanningData(result);
}
