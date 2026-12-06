import type { SveltePresentation } from '@writers-ide/plugins/svelte';
import { wordProcessingApi } from '@writers-ide/word-processing';
import { createWordProcessingFrontendEntry } from '../editor/prosemirror/word-processing.svelte';
import { createFormattingFrontendEntry } from '../editor/prosemirror/menu/basic/menu';
import { captureBundledPlanningCatalog, type PlanningCatalog } from './enablement-core';
import type { TrustedManifestEntry } from './manifest-component-assembly';
import {
	BUNDLED_WORD_PROCESSING_IDENTITY as provider,
	BUNDLED_BASIC_MENU_IDENTITY as consumer,
} from './bundled-identities';

export type BundledCatalog = {
	readonly catalog: PlanningCatalog;
	readonly entries: readonly TrustedManifestEntry<SveltePresentation>[];
};

/** Each owner retains this one capture for its entire session. */
export function createBundledCatalog(): BundledCatalog {
	const metadata = [
		{
			...provider,
			displayName: 'Editor integration',
			description:
				'Lets plugins work with the document editor. Disabling this stops dependent plugins, but leaves your document open and editable.',
			entry: 'bundled-word-processing',
		},
		{
			...consumer,
			displayName: 'Basic Menu',
			description: 'Basic text and block formatting toolbar.',
			entry: 'bundled-basic-menu',
		},
	];
	const api = { id: wordProcessingApi.id, major: wordProcessingApi.major };
	const components: PlanningCatalog['components'] = metadata.map((item, index) => ({
		...item,
		scope: 'application',
		styles: [],
		runtimeProfile: 'bundled',
		defaultEnabled: true,
		capabilities: index === 0 ? [] : ['contributions.toolbar'],
		permissions: [],
		provides: index === 0 ? [api] : [],
		commands: [],
		dependencies:
			index === 0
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
	}));
	const catalog = captureBundledPlanningCatalog({
		supportedProfiles: ['bundled'],
		packages: metadata.map(({ packageId, displayName, description }) => ({
			packageId,
			version: '0.1.0',
			displayName,
			description,
		})),
		components,
		resolution: {
			components: components.map(({ packageId, componentId, dependencies }) => ({
				packageId,
				componentId,
				blockers: [],
				dependencies: dependencies.map(({ alias }) => ({
					alias,
					binding: 'same-window',
					issues: [],
				})),
			})),
			requiredOrder: [provider, consumer],
			requiredCycles: [],
		},
	});
	const implementations = [createWordProcessingFrontendEntry(), createFormattingFrontendEntry()];
	const entries = metadata.map(({ packageId, componentId, entry }, index) =>
		Object.freeze({
			packageId,
			componentId,
			entry,
			implementation: Object.freeze(implementations[index]),
		}),
	);
	return Object.freeze({ catalog, entries: Object.freeze(entries) });
}
