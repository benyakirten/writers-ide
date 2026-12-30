import type {
	ManifestRuntimeComponent,
	ManifestRuntimeIdentity,
} from '../../manifest/manifest-runtime-catalog';
import { freezePlanningData, type PlanningCatalog } from '../planner/model';
import {
	BUNDLED_WORD_PROCESSING_IDENTITY as provider,
	BUNDLED_BASIC_MENU_IDENTITY as consumer,
	BUNDLED_PROJECT_OUTLINE_IDENTITY as outline,
	BUNDLED_PROJECT_OUTLINE_ENTRY as outlineEntry,
	BUNDLED_INSERT_ELEMENTS_IDENTITY as elements,
	BUNDLED_INSERT_ELEMENTS_ENTRY as elementsEntry,
	BUNDLED_TRIAL_COMMIT_HISTORY_IDENTITY as history,
	BUNDLED_TRIAL_COMMIT_HISTORY_ENTRY as historyEntry,
	BUNDLED_PROJECT_FILE_UPDATE_IDENTITY as fileUpdates,
	BUNDLED_PROJECT_FILE_UPDATE_ENTRY as fileUpdatesEntry,
	BUNDLED_REVISION_HISTORY_IDENTITY as revisions,
	BUNDLED_REVISION_HISTORY_ENTRY as revisionsEntry,
} from '../../bundled/bundled-identities';

const catalogs = new WeakSet<object>();
const encoder = new TextEncoder();
const api = { id: 'writers-ide.word-processing', major: 1 } as const;

export function isBundledPlanningCatalog(value: unknown): value is PlanningCatalog {
	return typeof value === 'object' && value !== null && catalogs.has(value);
}

function fail(): never {
	throw new Error('Invalid fixed bundled planning catalog');
}
function record(input: unknown, fields: readonly string[]): Record<string, unknown> {
	if (
		input === null ||
		typeof input !== 'object' ||
		![Object.prototype, null].includes(Object.getPrototypeOf(input))
	) {
		fail();
	}
	const keys = Reflect.ownKeys(input);
	if (
		keys.length !== fields.length ||
		keys.some((key) => typeof key !== 'string' || !fields.includes(key))
	) {
		fail();
	}
	const result: Record<string, unknown> = Object.create(null);
	for (const field of fields) {
		const descriptor = Object.getOwnPropertyDescriptor(input, field);
		if (!descriptor || !('value' in descriptor)) {
			fail();
		}
		result[field] = descriptor.value;
	}
	return result;
}
function array(input: unknown, length: number): unknown[] {
	if (
		!Array.isArray(input) ||
		input.length !== length ||
		Reflect.ownKeys(input).length !== length + 1
	) {
		fail();
	}
	const result: unknown[] = [];
	for (let index = 0; index < length; index++) {
		const descriptor = Object.getOwnPropertyDescriptor(input, String(index));
		if (!descriptor || !('value' in descriptor)) {
			fail();
		}
		result.push(descriptor.value);
	}
	return result;
}
function text(input: unknown, maximum: number): string {
	if (
		typeof input !== 'string' ||
		!input.trim() ||
		!input.isWellFormed() ||
		input.length > maximum ||
		encoder.encode(input).length > maximum
	) {
		fail();
	}
	return input;
}

// Check only the approved fixed graph. This is not a second dependency resolver.
function exact(input: unknown, expected: unknown): void {
	if (Array.isArray(expected)) {
		const values = array(input, expected.length);
		for (let index = 0; index < values.length; index++) {
			exact(values[index], expected[index]);
		}
	} else if (expected !== null && typeof expected === 'object') {
		const fields = Object.keys(expected);
		const values = record(input, fields);
		for (const [field, value] of Object.entries(expected)) {
			exact(values[field], value);
		}
	} else if (input !== expected) {
		fail();
	}
}

function component(input: unknown, profile: string): ManifestRuntimeComponent {
	const row = record(input, [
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
	const identity = row.packageId === provider.packageId ? provider : consumer;
	const isProvider = identity === provider;
	const result: ManifestRuntimeComponent = {
		...identity,
		displayName: text(row.displayName, 1024),
		description: text(row.description, 4096),
		scope: 'application',
		entry: text(row.entry, 1024),
		styles: [],
		runtimeProfile: profile,
		defaultEnabled: true,
		capabilities: isProvider ? [] : ['contributions.toolbar'],
		permissions: [],
		provides: isProvider ? [api] : [],
		commands: [],
		dependencies: isProvider
			? []
			: [
					{
						alias: 'editor',
						provider,
						version: '>=0.1.0 <1.0.0',
						optional: false,
						binding: 'instance',
						apis: [api],
						commands: [],
					},
				],
	};
	exact(input, result);
	return result;
}

function packageMetadata(input: unknown): PlanningCatalog['packages'][number] {
	const item = record(input, ['packageId', 'version', 'displayName', 'description']);
	const packageId = text(item.packageId, 514);
	if (
		(packageId !== provider.packageId && packageId !== consumer.packageId) ||
		item.version !== '0.1.0'
	) {
		fail();
	}
	return {
		packageId,
		version: '0.1.0',
		displayName: text(item.displayName, 1024),
		description: text(item.description, 4096),
	};
}

/** Capture once and retain the returned object for the bundled catalog lifetime.
 * Entry strings identify static callback registrations; they are not resource URLs.
 */
export function captureBundledPlanningCatalog(input: unknown): PlanningCatalog {
	const row = record(input, ['supportedProfiles', 'packages', 'components', 'resolution']);
	const profiles = array(row.supportedProfiles, 1);
	const profile = text(profiles[0], 256);
	const packageRows = array(row.packages, 2);
	const packages = packageRows.map(packageMetadata);
	const componentRows = array(row.components, 2);
	const components = componentRows.map((input) => component(input, profile));
	const packageIdentities = packages.map((item) => item.packageId);
	const componentIdentities = components.map((item) => item.packageId);
	const packageIds = new Set(packageIdentities);
	const componentIds = new Set(componentIdentities);
	if (packageIds.size !== 2 || componentIds.size !== 2) {
		fail();
	}
	const resolutions = components.map((item) => ({
		packageId: item.packageId,
		componentId: item.componentId,
		blockers: [],
		dependencies: item.dependencies.map(({ alias }) => ({
			alias,
			binding: 'same-window' as const,
			issues: [],
		})),
	}));
	const resolution = record(row.resolution, ['components', 'requiredOrder', 'requiredCycles']);
	const supplied = array(resolution.components, 2);
	for (const item of supplied) {
		const identity = record(item, ['packageId', 'componentId', 'blockers', 'dependencies']);
		const expected = resolutions.find((row) => row.packageId === identity.packageId);
		if (!expected) {
			fail();
		}
		exact(item, expected);
	}
	const suppliedIds = supplied.map(
		(item) => record(item, ['packageId', 'componentId', 'blockers', 'dependencies']).packageId,
	);
	const uniqueSuppliedIds = new Set(suppliedIds);
	if (uniqueSuppliedIds.size !== 2) {
		fail();
	}
	const requiredOrder: ManifestRuntimeIdentity[] = [{ ...provider }, { ...consumer }];
	exact(resolution.requiredOrder, requiredOrder);
	exact(resolution.requiredCycles, []);
	const result: PlanningCatalog = freezePlanningData({
		supportedProfiles: [profile],
		packages,
		components,
		resolution: { components: resolutions, requiredOrder, requiredCycles: [] },
	});
	catalogs.add(result);
	return result;
}

/** Append the fixed application-only registrations to a captured V1 static catalog. */
export function extendBundledSessionCatalog(
	base: unknown,
	includeTrialHistory = false,
	includeProjectFileUpdates = false,
	includeRevisionHistory = false,
	includeLegacyElements = true,
): PlanningCatalog {
	if (
		!isBundledPlanningCatalog(base) ||
		base.components.length !== 2 ||
		base.supportedProfiles[0] !== 'bundled'
	) {
		fail();
	}
	const providerEntry = base.components.find((row) => row.packageId === provider.packageId)?.entry;
	const consumerEntry = base.components.find((row) => row.packageId === consumer.packageId)?.entry;
	if (providerEntry !== 'bundled-word-processing' || consumerEntry !== 'bundled-basic-menu') {
		fail();
	}

	const registrations: Pick<
		ManifestRuntimeComponent,
		'packageId' | 'componentId' | 'entry' | 'displayName' | 'description'
	>[] = [
		{
			...outline,
			entry: outlineEntry,
			displayName: 'Project Outline',
			description: 'Navigate and organize chapters in the open project.',
		},
	];
	if (includeLegacyElements) {
		registrations.push({
			...elements,
			entry: elementsEntry,
			displayName: 'Insert Elements',
			description:
				'Set paragraphs and headings or insert explicit page breaks in the project editor.',
		});
	}
	if (includeTrialHistory) {
		registrations.push({
			...history,
			entry: historyEntry,
			displayName: 'Commit History',
			description: 'See and revisit retained revisions of the trial copy.',
		});
	}
	if (includeProjectFileUpdates) {
		registrations.push({
			...fileUpdates,
			entry: fileUpdatesEntry,
			displayName: 'Project File Update Scheduler',
			description: 'Requests periodic file updates after you allow it in the open project.',
		});
	}
	if (includeRevisionHistory) {
		registrations.push({
			...revisions,
			entry: revisionsEntry,
			displayName: 'Revision History',
			description: 'View and visit retained revisions in the open project.',
		});
	}
	const toolbarPackages = new Set<string>([
		outline.packageId,
		history.packageId,
		revisions.packageId,
	]);
	const packages = registrations.map(({ packageId, displayName, description }) => ({
		packageId,
		displayName,
		description,
		version: '0.1.0',
	}));
	const components = registrations.map((registration): ManifestRuntimeComponent => ({
		...registration,
		scope: 'application',
		styles: [],
		runtimeProfile: 'bundled',
		defaultEnabled: registration.packageId !== fileUpdates.packageId,
		capabilities: toolbarPackages.has(registration.packageId) ? ['contributions.toolbar'] : [],
		permissions: [],
		provides: [],
		commands: [],
		dependencies: [],
	}));
	const identities = registrations.map(({ packageId, componentId }) => ({
		packageId,
		componentId,
	}));
	const resolutions = identities.map((identity) => ({
		...identity,
		blockers: [],
		dependencies: [],
	}));
	const result: PlanningCatalog = freezePlanningData({
		...base,
		packages: [...base.packages, ...packages],
		components: [...base.components, ...components],
		resolution: {
			components: [...base.resolution.components, ...resolutions],
			requiredOrder: [...base.resolution.requiredOrder, ...identities],
			requiredCycles: base.resolution.requiredCycles,
		},
	});
	catalogs.add(result);
	return result;
}
