import {
	defineSveltePresentation,
	type SvelteFrontendEntry,
	type SveltePresentation,
} from '@writers-ide/plugins/svelte';
import type { Component } from 'svelte';
import type {
	CommitHistoryAccess,
	CommitHistoryProps,
} from '../../editor/local-project/revision-history/commit-history';
import { wordProcessingApi } from '@writers-ide/word-processing';
import {
	createInsertElementsFrontendEntry,
	InsertElementsSlot,
} from '../../editor/local-project/insert-elements/insert-elements.svelte';
import {
	createProjectOutlineFrontendEntry,
	ProjectOutlineSlot,
} from '../../editor/local-project/outline/project-outline.svelte';
import {
	createProjectFileUpdateFrontendEntry,
	type ProjectFileUpdateSlot,
} from '../../editor/local-project/file-updates/project-file-updates';
import {
	createProjectRevisionHistoryEntry,
	type ProjectRevisionHistorySlot,
} from '../../editor/local-project/revision-history/project-revision-history.svelte';
import { createWordProcessingFrontendEntry } from '../../editor/prosemirror/word-processing.svelte';
import { createFormattingFrontendEntry } from '../../editor/prosemirror/menu/basic/menu';
import {
	captureBundledPlanningCatalog,
	type PlanningCatalog,
} from '../enablement/core/enablement-core';
import { extendBundledSessionCatalog } from '../enablement/core/enablement-core-catalog';
import type { TrustedManifestEntry } from '../manifest/manifest-component-assembly';
import descriptor from './bundled-catalog.json';
import {
	BUNDLED_WORD_PROCESSING_IDENTITY as provider,
	BUNDLED_BASIC_MENU_IDENTITY as consumer,
	BUNDLED_PROJECT_OUTLINE_IDENTITY as outline,
	BUNDLED_PROJECT_OUTLINE_ENTRY as outlineEntry,
	BUNDLED_INSERT_ELEMENTS_IDENTITY as elements,
	BUNDLED_INSERT_ELEMENTS_ENTRY as elementsEntry,
	BUNDLED_TRIAL_COMMIT_HISTORY_IDENTITY as history,
	BUNDLED_TRIAL_COMMIT_HISTORY_ENTRY as historyEntry,
	BUNDLED_TRIAL_COMMIT_HISTORY_TOOLBAR as historyToolbar,
	BUNDLED_PROJECT_FILE_UPDATE_IDENTITY as fileUpdates,
	BUNDLED_PROJECT_FILE_UPDATE_ENTRY as fileUpdatesEntry,
	BUNDLED_REVISION_HISTORY_IDENTITY as revisions,
	BUNDLED_REVISION_HISTORY_ENTRY as revisionsEntry,
} from './bundled-identities';

export type BundledCatalog = {
	readonly catalog: PlanningCatalog;
	readonly entries: readonly TrustedManifestEntry<SveltePresentation>[];
};

export type TrialCommitHistoryRegistration = {
	access: CommitHistoryAccess;
	component: Component<CommitHistoryProps>;
};

type BundledRegistration = {
	packageId: string;
	componentId: string;
	entry: string;
	displayName: string;
	description: string;
	create: (
		ownCleanup?: (cleanup: Promise<void>) => void,
	) => TrustedManifestEntry<SveltePresentation>['implementation'];
};

// Entry keys select these trusted imports, never a URL or caller-supplied callback.
const registrations: readonly BundledRegistration[] = [
	{
		...provider,
		entry: 'bundled-word-processing',
		displayName: 'Editor integration',
		description:
			'Lets plugins work with the document editor. Disabling this stops dependent plugins, but leaves your document open and editable.',
		create: (ownCleanup) => createWordProcessingFrontendEntry(undefined, ownCleanup),
	},
	{
		...consumer,
		entry: 'bundled-basic-menu',
		displayName: 'Basic Menu',
		description: 'Basic text and block formatting toolbar.',
		create: createFormattingFrontendEntry,
	},
];

function fail(): never {
	throw new Error('Invalid compiled bundled catalog descriptor');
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
		const property = Object.getOwnPropertyDescriptor(input, field);
		if (!property || !('value' in property)) {
			fail();
		}
		result[field] = property.value;
	}
	return result;
}

function rows(input: unknown, length: number): unknown[] {
	if (
		!Array.isArray(input) ||
		input.length !== length ||
		Reflect.ownKeys(input).length !== length + 1
	) {
		fail();
	}
	const result: unknown[] = [];
	for (let index = 0; index < length; index++) {
		const property = Object.getOwnPropertyDescriptor(input, String(index));
		if (!property || !('value' in property)) {
			fail();
		}
		result.push(property.value);
	}
	return result;
}

function componentMetadata(input: unknown) {
	const row = record(input, [
		'packageId',
		'componentId',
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
	const registration = registrations.find(
		(item) => item.packageId === row.packageId && item.componentId === row.componentId,
	);
	if (!registration || registration.entry !== row.entry || row.runtimeProfile !== 'bundled') {
		fail();
	}
	return {
		...row,
		packageId: registration.packageId,
		componentId: registration.componentId,
		displayName: registration.displayName,
		description: registration.description,
	};
}

function packageMetadata(input: unknown) {
	const row = record(input, ['packageId', 'version']);
	const registration = registrations.find((item) => item.packageId === row.packageId);
	if (!registration) {
		fail();
	}
	return {
		...row,
		displayName: registration.displayName,
		description: registration.description,
	};
}

/** Validate the build-time structure against the fixed graph and real SDK declaration. */
export function captureBundledCatalogStructure(input: unknown): PlanningCatalog {
	const row = record(input, ['catalogId', 'supportedProfiles', 'packages', 'components']);
	const profiles = rows(row.supportedProfiles, 1);
	if (row.catalogId !== 'writers-ide.bundled/1' || profiles[0] !== 'bundled') {
		fail();
	}
	const packageRows = rows(row.packages, 2);
	const packages = packageRows.map(packageMetadata);
	const componentRows = rows(row.components, 2);
	const components = componentRows.map(componentMetadata);
	const resolutions = components.map(({ packageId, componentId }) => ({
		packageId,
		componentId,
		blockers: [],
		dependencies:
			packageId === consumer.packageId
				? [{ alias: 'editor', binding: 'same-window', issues: [] }]
				: [],
	}));
	const catalog = captureBundledPlanningCatalog({
		supportedProfiles: profiles,
		packages,
		components,
		resolution: {
			components: resolutions,
			requiredOrder: [provider, consumer],
			requiredCycles: [],
		},
	});
	const providerDeclaration = catalog.components.find(
		(item) => item.packageId === provider.packageId,
	);
	const api = providerDeclaration?.provides[0];
	if (api?.id !== wordProcessingApi.id || api.major !== wordProcessingApi.major) {
		fail();
	}
	return catalog;
}

function createStaticEntry(
	{ packageId, componentId, entry }: PlanningCatalog['components'][number],
	ownCleanup?: (cleanup: Promise<void>) => void,
): TrustedManifestEntry<SveltePresentation> {
	const registration = registrations.find(
		(item) =>
			item.packageId === packageId && item.componentId === componentId && item.entry === entry,
	);
	if (!registration) {
		fail();
	}
	return Object.freeze({
		packageId,
		componentId,
		entry,
		implementation: Object.freeze(registration.create(ownCleanup)),
	});
}

/** Each owner retains this one capture for its entire session. */
export function createBundledCatalog(
	ownCleanup?: (cleanup: Promise<void>) => void,
	outlineSlot = new ProjectOutlineSlot(),
	elementsSlot: InsertElementsSlot | null = new InsertElementsSlot(),
	trialCommitHistory?: TrialCommitHistoryRegistration,
	fileUpdateSlot?: ProjectFileUpdateSlot,
	revisionHistorySlot?: ProjectRevisionHistorySlot,
): BundledCatalog {
	const base = captureBundledCatalogStructure(descriptor);
	const catalog = extendBundledSessionCatalog(
		base,
		!!trialCommitHistory,
		!!fileUpdateSlot,
		!!revisionHistorySlot,
		!!elementsSlot,
	);
	const entries = base.components.map((component) => createStaticEntry(component, ownCleanup));
	const implementation = createProjectOutlineFrontendEntry(outlineSlot);
	entries.push(
		Object.freeze({
			...outline,
			entry: outlineEntry,
			implementation: Object.freeze(implementation),
		}),
	);
	if (elementsSlot) {
		entries.push(
			Object.freeze({
				...elements,
				entry: elementsEntry,
				implementation: Object.freeze(createInsertElementsFrontendEntry(elementsSlot)),
			}),
		);
	}
	if (trialCommitHistory) {
		const { access, component } = trialCommitHistory;
		const implementation: SvelteFrontendEntry = {
			activate(context) {
				const presentation = defineSveltePresentation(component, { access });
				context.contributions.toolbar({
					id: historyToolbar,
					name: 'Commit History',
					horizontal: { presentation, size: 3 },
					vertical: { presentation, size: 3 },
				});
			},
		};
		entries.push(
			Object.freeze({
				...history,
				entry: historyEntry,
				implementation: Object.freeze(implementation),
			}),
		);
	}
	if (fileUpdateSlot) {
		entries.push(
			Object.freeze({
				...fileUpdates,
				entry: fileUpdatesEntry,
				implementation: Object.freeze(createProjectFileUpdateFrontendEntry(fileUpdateSlot)),
			}),
		);
	}
	if (revisionHistorySlot) {
		entries.push(
			Object.freeze({
				...revisions,
				entry: revisionsEntry,
				implementation: Object.freeze(createProjectRevisionHistoryEntry(revisionHistorySlot)),
			}),
		);
	}
	return Object.freeze({ catalog, entries: Object.freeze(entries) });
}
