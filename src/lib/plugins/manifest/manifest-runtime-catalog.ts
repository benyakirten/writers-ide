// Private fixture data boundary. These declarations carry no loading or native authority.
export const MANIFEST_RUNTIME_LIMITS = Object.freeze({
	packages: 4,
	components: 8,
	jsonBytes: 2_097_152,
	windows: 2,
	projectsPerWindow: 2,
	slotsPerWindow: 16,
});

export type ManifestRuntimeIdentity = {
	readonly packageId: string;
	readonly componentId: string;
};
type Api = { readonly id: string; readonly major: number };
type Command = { readonly id: string; readonly contractId: string; readonly major: number };
type Permission = {
	readonly operation:
		| 'project.files.list'
		| 'project.files.read'
		| 'external.open'
		| 'project.content.read';
	readonly resource: 'project' | 'http-https';
};
export type ManifestRuntimeDependency = {
	readonly alias: string;
	readonly provider: ManifestRuntimeIdentity;
	readonly version: string | null;
	readonly optional: boolean;
	readonly binding: 'instance' | 'selected-project';
	readonly apis: readonly Api[];
	readonly commands: readonly (Command & { readonly alias: string })[];
};
export type ManifestRuntimeComponent = ManifestRuntimeIdentity & {
	readonly displayName: string;
	readonly description: string;
	readonly scope: 'application' | 'project';
	readonly entry: string;
	readonly styles: readonly string[];
	readonly runtimeProfile: string;
	readonly defaultEnabled: boolean;
	readonly capabilities: readonly (
		| 'contributions.toolbar'
		| 'contributions.view'
		| 'contributions.command'
	)[];
	readonly permissions: readonly Permission[];
	readonly provides: readonly Api[];
	readonly commands: readonly Command[];
	readonly dependencies: readonly ManifestRuntimeDependency[];
};
export type ManifestRuntimeBlocker =
	| { readonly code: 'unsupported-profile'; readonly profile: string }
	| { readonly code: 'self-dependency' | 'required-dependency'; readonly alias: string }
	| { readonly code: 'required-cycle'; readonly cycleIndex: number };
export type ManifestRuntimeDependencyIssue =
	| {
			readonly code:
				| 'missing-package'
				| 'missing-component'
				| 'self-dependency'
				| 'version-mismatch'
				| 'invalid-binding'
				| 'provider-blocked';
	  }
	| ({ readonly code: 'missing-api' } & Api)
	| ({ readonly code: 'missing-command' } & Command);
export type ManifestRuntimeResolutionComponent = ManifestRuntimeIdentity & {
	readonly blockers: readonly ManifestRuntimeBlocker[];
	readonly dependencies: readonly {
		readonly alias: string;
		readonly binding: 'same-window' | 'same-project-opening' | 'selected-project-lease' | null;
		readonly issues: readonly ManifestRuntimeDependencyIssue[];
	}[];
};
export type ManifestRuntimeCatalog = {
	readonly schemaVersion: 1;
	readonly caseId: string;
	readonly supportedProfiles: readonly string[];
	readonly fingerprints: readonly { readonly packageId: string; readonly sha256: string }[];
	readonly packages: readonly {
		readonly packageId: string;
		readonly version: string;
		readonly displayName: string;
		readonly description: string;
	}[];
	readonly components: readonly ManifestRuntimeComponent[];
	readonly resolution: {
		readonly components: readonly ManifestRuntimeResolutionComponent[];
		readonly requiredOrder: readonly ManifestRuntimeIdentity[];
		readonly requiredCycles: readonly (readonly ManifestRuntimeIdentity[])[];
	};
};

const encoder = new TextEncoder();
function fail(field: string): never {
	throw new Error(`Invalid manifest-runtime catalog: ${field}`);
}
function object(value: unknown, fields: readonly string[]): Record<string, unknown> {
	if (
		value === null ||
		typeof value !== 'object' ||
		![Object.prototype, null].includes(Object.getPrototypeOf(value))
	) {
		fail('expected plain record');
	}
	const descriptors = Object.getOwnPropertyDescriptors(value);
	const keys = Reflect.ownKeys(value);
	if (
		keys.length !== fields.length ||
		keys.some((key) => typeof key !== 'string' || !fields.includes(key)) ||
		fields.some((key) => !descriptors[key] || !('value' in descriptors[key]))
	) {
		fail('unknown, missing or accessor field');
	}
	return value as Record<string, unknown>;
}
function array<T>(value: unknown, max: number, read: (item: unknown) => T): T[] {
	if (!Array.isArray(value) || value.length > max) {
		fail('array limit or type');
	}
	// Do not execute caller-supplied array accessors or silently accept sparse arrays.
	const keys = Reflect.ownKeys(value);
	if (keys.length !== value.length + 1) {
		fail('array fields');
	}
	const result: T[] = [];
	for (let index = 0; index < value.length; index++) {
		const descriptor = Object.getOwnPropertyDescriptor(value, String(index));
		if (!descriptor || !('value' in descriptor)) {
			fail('sparse or accessor array');
		}
		result.push(read(descriptor.value));
	}
	return result;
}
function text(value: unknown, max = 256): string {
	if (
		typeof value !== 'string' ||
		value.trim().length === 0 ||
		encoder.encode(value).length > max
	) {
		fail('text limit or type');
	}
	// Rust strings cannot contain unpaired UTF-16 surrogates.
	for (const character of value) {
		const code = character.charCodeAt(0);
		if (character.length === 1 && code >= 0xd800 && code <= 0xdfff) {
			fail('invalid Unicode');
		}
	}
	return value;
}
function machine(value: unknown): string {
	const result = text(value);
	if (!/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(result)) {
		fail('machine identifier');
	}
	return result;
}
function packageId(value: unknown): string {
	const result = text(value, 514);
	const parts = result.startsWith('@') ? result.slice(1).split('/') : [result];
	if (parts.length !== (result.startsWith('@') ? 2 : 1)) {
		fail('package identity');
	}
	parts.forEach(machine);
	return result;
}
function identity(value: unknown): ManifestRuntimeIdentity {
	const row = object(value, ['packageId', 'componentId']);
	return { packageId: packageId(row.packageId), componentId: machine(row.componentId) };
}
function identityFields(row: Record<string, unknown>): ManifestRuntimeIdentity {
	return { packageId: packageId(row.packageId), componentId: machine(row.componentId) };
}
function key(value: ManifestRuntimeIdentity): string {
	return JSON.stringify([value.packageId, value.componentId]);
}
function integer(value: unknown, minimum = 1): number {
	if (typeof value !== 'number' || !Number.isSafeInteger(value) || value < minimum) {
		fail('safe integer');
	}
	return value;
}
function boolean(value: unknown): boolean {
	if (typeof value !== 'boolean') {
		fail('boolean');
	}
	return value;
}
function choice<T extends string>(value: unknown, choices: readonly T[]): T {
	if (typeof value !== 'string' || !choices.includes(value as T)) {
		fail('enum');
	}
	return value as T;
}
function unique<T>(values: T[], getKey: (value: T) => string): T[] {
	const keys = values.map(getKey);
	const uniqueKeys = new Set(keys);
	if (uniqueKeys.size !== keys.length) {
		fail('duplicate declaration');
	}
	return values;
}
function api(value: unknown): Api {
	const row = object(value, ['id', 'major']);
	return { id: text(row.id), major: integer(row.major) };
}
function command(value: unknown): Command {
	const row = object(value, ['id', 'contractId', 'major']);
	return { id: text(row.id), contractId: text(row.contractId), major: integer(row.major) };
}
function apiList(value: unknown): Api[] {
	return unique(array(value, 32, api), (item) => JSON.stringify([item.id, item.major]));
}
function resource(value: unknown, extensions: readonly string[]): string {
	const path = text(value, 1024);
	const parts = path.split('/');
	if (
		parts.length > 16 ||
		/[\\:<>"|?*]/.test(path) ||
		Array.from(path).some(
			(character) => character.charCodeAt(0) < 32 || character.charCodeAt(0) === 127,
		) ||
		parts.some(
			(part) =>
				part === '' ||
				part === '.' ||
				part === '..' ||
				/[. ]$/.test(part) ||
				/^(?:con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³])(?:\.|$)/i.test(part),
		) ||
		!extensions.some((extension) => path.endsWith(extension))
	) {
		fail('literal resource path');
	}
	return path;
}
function dependencyCommand(value: unknown): Command & { readonly alias: string } {
	const item = object(value, ['alias', 'id', 'contractId', 'major']);
	return {
		alias: text(item.alias),
		id: text(item.id),
		contractId: text(item.contractId),
		major: integer(item.major),
	};
}
function permission(value: unknown): Permission {
	const row = object(value, ['operation', 'resource']);
	const operation = choice(row.operation, [
		'project.files.list',
		'project.files.read',
		'external.open',
		'project.content.read',
	]);
	const resource = choice(row.resource, ['project', 'http-https']);
	if ((operation === 'external.open') !== (resource === 'http-https')) {
		fail('permission pair');
	}
	return { operation, resource };
}
function dependency(value: unknown): ManifestRuntimeDependency {
	const row = object(value, [
		'alias',
		'provider',
		'version',
		'optional',
		'binding',
		'apis',
		'commands',
	]);
	return {
		alias: machine(row.alias),
		provider: identity(row.provider),
		// Requirements are producer-owned normalized text, not JavaScript SemVer policy.
		version: row.version === null ? null : text(row.version, 65_536),
		optional: boolean(row.optional),
		binding: choice(row.binding, ['instance', 'selected-project']),
		apis: apiList(row.apis),
		commands: unique(array(row.commands, 32, dependencyCommand), (item) => item.alias),
	};
}
function component(value: unknown): ManifestRuntimeComponent {
	const row = object(value, [
		'packageId',
		'componentId',
		'displayName',
		'description',
		'scope',
		'entry',
		'styles',
		'runtimeProfile',
		'defaultEnabled',
		'capabilities',
		'permissions',
		'provides',
		'commands',
		'dependencies',
	]);
	const result: ManifestRuntimeComponent = {
		...identityFields(row),
		displayName: text(row.displayName, 1024),
		description: text(row.description, 4096),
		scope: choice(row.scope, ['application', 'project']),
		entry: resource(row.entry, ['.js', '.mjs']),
		styles: array(row.styles, 16, (value) => resource(value, ['.css'])),
		runtimeProfile: text(row.runtimeProfile, 65_536),
		defaultEnabled: boolean(row.defaultEnabled),
		capabilities: unique(
			array(row.capabilities, 3, (value) =>
				choice(value, ['contributions.toolbar', 'contributions.view', 'contributions.command']),
			),
			(value) => value,
		),
		permissions: unique(array(row.permissions, 4, permission), (value) =>
			JSON.stringify([value.operation, value.resource]),
		),
		provides: apiList(row.provides),
		commands: unique(array(row.commands, 32, command), (value) => value.id),
		dependencies: unique(array(row.dependencies, 64, dependency), (value) => value.alias),
	};
	unique([...result.dependencies], (value) => JSON.stringify([key(value.provider), value.binding]));
	for (const item of result.dependencies) {
		if (key(item.provider) === key(result)) {
			fail('self dependency declaration');
		}
		if (item.binding === 'selected-project' && (!item.optional || result.scope !== 'application')) {
			fail('selected-project declaration');
		}
	}
	if (
		result.scope === 'application' &&
		result.permissions.some((value) => value.resource === 'project')
	) {
		fail('application project permission');
	}
	return result;
}
function blocker(value: unknown): ManifestRuntimeBlocker {
	if (value === null || typeof value !== 'object') {
		fail('blocker');
	}
	const code = Object.getOwnPropertyDescriptor(value, 'code')?.value;
	switch (code) {
		case 'unsupported-profile': {
			const row = object(value, ['code', 'profile']);
			return { code, profile: text(row.profile, 65_536) };
		}
		case 'self-dependency':
		case 'required-dependency': {
			const row = object(value, ['code', 'alias']);
			return { code, alias: machine(row.alias) };
		}
		case 'required-cycle': {
			const row = object(value, ['code', 'cycleIndex']);
			return { code, cycleIndex: integer(row.cycleIndex, 0) };
		}
		default:
			return fail('blocker code');
	}
}
function issue(value: unknown): ManifestRuntimeDependencyIssue {
	if (value === null || typeof value !== 'object') {
		fail('dependency issue');
	}
	const code = Object.getOwnPropertyDescriptor(value, 'code')?.value;
	switch (code) {
		case 'missing-package':
		case 'missing-component':
		case 'self-dependency':
		case 'version-mismatch':
		case 'invalid-binding':
		case 'provider-blocked':
			object(value, ['code']);
			return { code };
		case 'missing-api': {
			const row = object(value, ['code', 'id', 'major']);
			return { code, id: text(row.id), major: integer(row.major) };
		}
		case 'missing-command': {
			const row = object(value, ['code', 'id', 'contractId', 'major']);
			return {
				code,
				id: text(row.id),
				contractId: text(row.contractId),
				major: integer(row.major),
			};
		}
		default:
			return fail('dependency issue code');
	}
}
function resolvedDependency(
	value: unknown,
): ManifestRuntimeResolutionComponent['dependencies'][number] {
	const item = object(value, ['alias', 'binding', 'issues']);
	return {
		alias: machine(item.alias),
		binding:
			item.binding === null
				? null
				: choice(item.binding, [
						'same-window',
						'same-project-opening',
						'selected-project-lease',
					] as const),
		issues: unique(array(item.issues, 70, issue), JSON.stringify),
	};
}
function resolved(value: unknown): ManifestRuntimeResolutionComponent {
	const row = object(value, ['packageId', 'componentId', 'blockers', 'dependencies']);
	return {
		...identityFields(row),
		blockers: unique(array(row.blockers, 138, blocker), JSON.stringify),
		dependencies: unique(array(row.dependencies, 64, resolvedDependency), (value) => value.alias),
	};
}
function freeze<T>(value: T): T {
	if (value !== null && typeof value === 'object') {
		for (const child of Object.values(value)) {
			freeze(child);
		}
		Object.freeze(value);
	}
	return value;
}

function fingerprint(value: unknown): ManifestRuntimeCatalog['fingerprints'][number] {
	const item = object(value, ['packageId', 'sha256']);
	if (typeof item.sha256 !== 'string' || !/^[0-9a-f]{64}$/.test(item.sha256)) {
		fail('SHA-256 fingerprint');
	}
	return { packageId: packageId(item.packageId), sha256: item.sha256 };
}
function packageMetadata(value: unknown): ManifestRuntimeCatalog['packages'][number] {
	const item = object(value, ['packageId', 'version', 'displayName', 'description']);
	return {
		packageId: packageId(item.packageId),
		version: text(item.version, 65_536),
		displayName: text(item.displayName, 1024),
		description: text(item.description, 4096),
	};
}

/** Copies and validates fixture data. This does not authenticate or rerun its resolver. */
export function captureManifestRuntimeCatalog(
	value: unknown,
	expectedCaseId: string,
): ManifestRuntimeCatalog {
	const row = object(value, [
		'schemaVersion',
		'caseId',
		'supportedProfiles',
		'fingerprints',
		'packages',
		'components',
		'resolution',
	]);
	if (row.schemaVersion !== 1 || text(row.caseId) !== text(expectedCaseId)) {
		fail('schema version or case identifier');
	}
	const resolution = object(row.resolution, ['components', 'requiredOrder', 'requiredCycles']);
	const result: ManifestRuntimeCatalog = {
		schemaVersion: 1,
		caseId: expectedCaseId,
		supportedProfiles: unique(
			array(row.supportedProfiles, 8, (value) => text(value, 65_536)),
			(value) => value,
		),
		fingerprints: unique(
			array(row.fingerprints, MANIFEST_RUNTIME_LIMITS.packages, fingerprint),
			(value) => value.packageId,
		),
		packages: unique(
			array(row.packages, MANIFEST_RUNTIME_LIMITS.packages, packageMetadata),
			(value) => value.packageId,
		),
		components: unique(array(row.components, MANIFEST_RUNTIME_LIMITS.components, component), key),
		resolution: {
			components: unique(
				array(resolution.components, MANIFEST_RUNTIME_LIMITS.components, resolved),
				key,
			),
			requiredOrder: unique(
				array(resolution.requiredOrder, MANIFEST_RUNTIME_LIMITS.components, identity),
				key,
			),
			requiredCycles: array(
				resolution.requiredCycles,
				MANIFEST_RUNTIME_LIMITS.components,
				(value) => unique(array(value, MANIFEST_RUNTIME_LIMITS.components, identity), key),
			),
		},
	};
	const packageIds = result.packages.map((value) => value.packageId);
	const packages = new Set(packageIds);
	if (
		result.fingerprints.length !== packages.size ||
		result.fingerprints.some((value) => !packages.has(value.packageId))
	) {
		fail('fingerprint coverage');
	}
	if (
		result.packages.some(
			(value) => !result.components.some((item) => item.packageId === value.packageId),
		)
	) {
		fail('package component coverage');
	}
	const declarationEntries = result.components.map((value) => [key(value), value] as const);
	const declarations = new Map(declarationEntries);
	if (
		result.components.some((value) => !packages.has(value.packageId)) ||
		result.resolution.components.length !== declarations.size
	) {
		fail('catalog/result coverage');
	}
	const cycleMembers = new Set<string>();
	for (const cycle of result.resolution.requiredCycles) {
		if (cycle.length === 0) {
			fail('empty cycle group');
		}
		for (const member of cycle) {
			if (!declarations.has(key(member)) || cycleMembers.has(key(member))) {
				fail('cycle reference');
			}
			cycleMembers.add(key(member));
		}
	}
	for (const item of result.resolution.components) {
		const declaration = declarations.get(key(item));
		if (!declaration || item.dependencies.length !== declaration.dependencies.length) {
			fail('resolution declaration coverage');
		}
		for (const dependency of item.dependencies) {
			const source = declaration.dependencies.find((value) => value.alias === dependency.alias);
			if (!source) {
				fail('resolution dependency alias');
			}
			if (
				!declarations.has(key(source.provider)) &&
				!dependency.issues.some(
					(value) => value.code === 'missing-package' || value.code === 'missing-component',
				)
			) {
				fail('unreported missing provider');
			}
		}
		for (const reason of item.blockers) {
			if (reason.code === 'required-cycle') {
				if (
					!result.resolution.requiredCycles[reason.cycleIndex]?.some(
						(value) => key(value) === key(item),
					)
				) {
					fail('cycle blocker reference');
				}
			} else if (reason.code === 'required-dependency' || reason.code === 'self-dependency') {
				if (!declaration.dependencies.some((value) => value.alias === reason.alias)) {
					fail('blocker alias reference');
				}
			}
		}
	}
	const eligibleComponents = result.resolution.components.filter(
		(value) => value.blockers.length === 0,
	);
	const eligibleKeys = eligibleComponents.map(key);
	const eligible = new Set(eligibleKeys);
	if (
		result.resolution.requiredOrder.length !== eligible.size ||
		result.resolution.requiredOrder.some((value) => !eligible.has(key(value)))
	) {
		fail('eligible order coverage');
	}
	// Bound copied object input too. No runtime data or caller-owned objects are retained.
	const json = JSON.stringify(result);
	const bytes = encoder.encode(json);
	if (bytes.length > MANIFEST_RUNTIME_LIMITS.jsonBytes) {
		fail('JSON byte limit');
	}
	return freeze(result);
}

/** Byte-oriented entry point; file acquisition must independently stop at cap + 1. */
export function parseManifestRuntimeCatalog(
	bytes: Uint8Array,
	expectedCaseId: string,
): ManifestRuntimeCatalog {
	if (!(bytes instanceof Uint8Array) || bytes.byteLength > MANIFEST_RUNTIME_LIMITS.jsonBytes) {
		fail('JSON byte limit or type');
	}
	const text = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
	return captureManifestRuntimeCatalog(JSON.parse(text), expectedCaseId);
}
