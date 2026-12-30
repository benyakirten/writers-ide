import { describe, expect, it } from 'vitest';
import { flushSync } from 'svelte';
import type { SveltePresentation } from '@writers-ide/plugins/svelte';
import { wordProcessingApi, type WordProcessingApi } from '@writers-ide/word-processing';
import { ProjectOutlineSlot } from '../../editor/local-project/outline/project-outline.svelte';
import { ProjectFileUpdateSlot } from '../../editor/local-project/file-updates/project-file-updates';

import { BarItemRegistry } from '../../editor/state/docking/bar-item-registry.svelte';
import { TabStateRegistry } from '../../editor/state/tabs/tab-state-registry.svelte';
import { createWordProcessingFrontendEntry } from '../../editor/prosemirror/word-processing.svelte';
import type { FormattingService } from '../../editor/prosemirror/menu/basic/contracts';
import {
	createApplicationComponentHost,
	applicationComponentPlacementId,
} from '../host/application-component-host.svelte';
import { captureBundledCatalogStructure, createBundledCatalog } from './bundled-catalog';
import descriptor from './bundled-catalog.json';
import { BundledSessionSource } from './bundled-session-source';
import { EnablementCoreCoordinator } from '../enablement/core/enablement-core';
import {
	BUNDLED_WORD_PROCESSING_IDENTITY as provider,
	BUNDLED_BASIC_MENU_IDENTITY as consumer,
	BUNDLED_PROJECT_OUTLINE_IDENTITY as outline,
	BUNDLED_PROJECT_OUTLINE_PLACEMENT_ID as outlinePlacement,
	BUNDLED_INSERT_ELEMENTS_IDENTITY as elements,
	BUNDLED_TRIAL_COMMIT_HISTORY_IDENTITY as history,
	BUNDLED_PROJECT_FILE_UPDATE_IDENTITY as scheduler,
	BUNDLED_BASIC_MENU_PLACEMENT_ID as placement,
} from './bundled-identities';

async function settle(): Promise<void> {
	for (let index = 0; index < 12; index++) {
		await Promise.resolve();
	}
	flushSync();
}

describe('static bundled catalog and frontend entries', () => {
	it('uses the shared descriptor without putting display metadata or callbacks in it', () => {
		const original = structuredClone(descriptor);
		const catalog = captureBundledCatalogStructure(descriptor);
		const packages = catalog.packages.map(
			({ displayName: _name, description: _description, ...row }) => row,
		);
		const components = catalog.components.map(
			({ displayName: _name, description: _description, ...row }) => row,
		);
		expect(packages).toEqual(descriptor.packages);
		expect(components).toEqual(descriptor.components);
		expect(catalog.supportedProfiles).toEqual(descriptor.supportedProfiles);
		expect(descriptor.catalogId).toBe('writers-ide.bundled/1');
		const session = createBundledCatalog().catalog;
		expect(session.packages.slice(0, 2)).toEqual(catalog.packages);
		expect(session.components.slice(0, 2)).toEqual(catalog.components);
		expect(session.resolution.components.slice(0, 2)).toEqual(catalog.resolution.components);
		expect(descriptor).toEqual(original);
	});

	it('adds only the fixed opt-in history registration without changing the regular catalog', () => {
		const regular = createBundledCatalog();
		const trial = createBundledCatalog(undefined, undefined, undefined, {
			access: { read: () => ({ busy: false }), visit: () => {} },
			component: () => ({}),
		});
		expect(regular.catalog.components).toHaveLength(4);
		expect(trial.catalog.components.slice(0, 4)).toEqual(regular.catalog.components);
		expect(trial.catalog.components.at(-1)).toMatchObject({
			...history,
			scope: 'application',
			defaultEnabled: true,
			capabilities: ['contributions.toolbar'],
			permissions: [],
			commands: [],
			dependencies: [],
		});
		expect(trial.entries.at(-1)).toMatchObject(history);
	});

	it('offers the scheduler only in the trial and seeds a disabled choice without native permissions', () => {
		const regular = createBundledCatalog();
		const slot = new ProjectFileUpdateSlot();
		const trial = createBundledCatalog(undefined, undefined, undefined, undefined, slot);
		expect(trial.catalog.components.slice(0, -1)).toEqual(regular.catalog.components);
		expect(trial.catalog.components.at(-1)).toMatchObject({
			...scheduler,
			defaultEnabled: false,
			permissions: [],
			capabilities: [],
		});
		expect(trial.entries.at(-1)).toMatchObject(scheduler);
		expect(new BundledSessionSource(trial.catalog).read().applications).toContainEqual({
			...scheduler,
			choice: 'disabled',
		});
		expect(slot.panel).toBeUndefined();
	});

	it('validates identities rather than using descriptor array positions as roles', () => {
		const reversed = structuredClone(descriptor);
		reversed.packages.reverse();
		reversed.components.reverse();
		const catalog = captureBundledCatalogStructure(reversed);
		expect(catalog.components[0]).toMatchObject({ ...consumer, displayName: 'Basic Menu' });
		expect(catalog.components[1]).toMatchObject({ ...provider, displayName: 'Editor integration' });
		expect(catalog.resolution.requiredOrder).toEqual([provider, consumer]);
	});

	const mutations: [string, (value: typeof descriptor) => void][] = [
		[
			'catalog identity',
			(value) => {
				value.catalogId = 'other';
			},
		],
		[
			'profile',
			(value) => {
				value.supportedProfiles[0] = 'other';
			},
		],
		[
			'missing package',
			(value) => {
				value.packages.pop();
			},
		],
		[
			'extra package',
			(value) => {
				value.packages.push(value.packages[0]);
			},
		],
		[
			'duplicate package',
			(value) => {
				value.packages[1] = value.packages[0];
			},
		],
		[
			'missing component',
			(value) => {
				value.components.pop();
			},
		],
		[
			'extra component',
			(value) => {
				value.components.push(value.components[0]);
			},
		],
		[
			'duplicate component',
			(value) => {
				value.components[1] = value.components[0];
			},
		],
		[
			'package version',
			(value) => {
				value.packages[0].version = '2.0.0';
			},
		],
		[
			'component identity',
			(value) => {
				value.components[0].componentId = 'other';
			},
		],
		[
			'scope',
			(value) => {
				value.components[0].scope = 'project';
			},
		],
		[
			'default',
			(value) => {
				value.components[0].defaultEnabled = false;
			},
		],
		[
			'entry substitution',
			(value) => {
				value.components[0].entry = value.components[1].entry;
			},
		],
		[
			'component profile',
			(value) => {
				value.components[0].runtimeProfile = 'other';
			},
		],
		[
			'API major',
			(value) => {
				value.components[0].provides[0].major = 2;
			},
		],
		[
			'API identity',
			(value) => {
				value.components[0].provides[0].id = 'other';
			},
		],
		[
			'dependency alias',
			(value) => {
				value.components[1].dependencies[0].alias = 'other';
			},
		],
		[
			'dependency range',
			(value) => {
				value.components[1].dependencies[0].version = '*';
			},
		],
		[
			'dependency provider',
			(value) => {
				value.components[1].dependencies[0].provider.componentId = 'other';
			},
		],
		[
			'optional dependency',
			(value) => {
				value.components[1].dependencies[0].optional = true;
			},
		],
		[
			'dependency binding',
			(value) => {
				value.components[1].dependencies[0].binding = 'selected-project';
			},
		],
		[
			'missing dependency',
			(value) => {
				value.components[1].dependencies.pop();
			},
		],
		[
			'capability',
			(value) => {
				value.components[1].capabilities[0] = 'contributions.view';
			},
		],
		[
			'styles',
			(value) => {
				Object.assign(value.components[0], { styles: ['other.css'] });
			},
		],
		[
			'native permissions',
			(value) => {
				Object.assign(value.components[0], { permissions: ['project.files'] });
			},
		],
		[
			'commands',
			(value) => {
				Object.assign(value.components[0], { commands: [{ id: 'other' }] });
			},
		],
		[
			'root fields',
			(value) => {
				Object.assign(value, { artifact: 'invented' });
			},
		],
		[
			'package fields',
			(value) => {
				Object.assign(value.packages[0], { fingerprint: 'invented' });
			},
		],
		[
			'component fields',
			(value) => {
				Object.assign(value.components[0], { nativePath: '/other' });
			},
		],
		[
			'nested API fields',
			(value) => {
				Object.assign(value.components[0].provides[0], { grant: true });
			},
		],
		[
			'display metadata',
			(value) => {
				Object.assign(value.components[0], { displayName: 'Other' });
			},
		],
	];
	it.each(mutations)('rejects incompatible descriptor %s without fallback', (_label, mutate) => {
		const value = structuredClone(descriptor);
		mutate(value);
		expect(() => captureBundledCatalogStructure(value)).toThrow();
	});

	it('does not execute descriptor accessors or accept incomplete fields', () => {
		const accessor = structuredClone(descriptor);
		let called = false;
		Object.defineProperty(accessor, 'catalogId', {
			get() {
				called = true;
				return descriptor.catalogId;
			},
		});
		expect(() => captureBundledCatalogStructure(accessor)).toThrow();
		expect(called).toBe(false);
		const missing = structuredClone(descriptor);
		Reflect.deleteProperty(missing.components[0], 'styles');
		expect(() => captureBundledCatalogStructure(missing)).toThrow();
	});
	it('captures a frozen fixed graph once per owner with static entry labels and matching callbacks', () => {
		const { catalog, entries } = createBundledCatalog();
		expect(catalog.packages.map((row) => row.version)).toEqual([
			'0.1.0',
			'0.1.0',
			'0.1.0',
			'0.1.0',
		]);
		expect(catalog.resolution.requiredOrder).toEqual([provider, consumer, outline, elements]);
		expect(catalog.components.map((row) => row.displayName)).toEqual([
			'Editor integration',
			'Basic Menu',
			'Project Outline',
			'Insert Elements',
		]);
		expect(
			catalog.components.every((row) => row.scope === 'application' && row.defaultEnabled),
		).toBe(true);
		expect(catalog.components[0].description).toBe(
			'Lets plugins work with the document editor. Disabling this stops dependent plugins, but leaves your document open and editable.',
		);
		expect(catalog.components[0].provides).toEqual([
			{ id: wordProcessingApi.id, major: wordProcessingApi.major },
		]);
		expect(catalog.components[1].dependencies).toEqual([
			{
				alias: 'editor',
				provider,
				version: '>=0.1.0 <1.0.0',
				optional: false,
				binding: 'instance',
				apis: [{ id: wordProcessingApi.id, major: wordProcessingApi.major }],
				commands: [],
			},
		]);
		expect(catalog.components[2]).toMatchObject({
			packageId: '@writers-ide/project-outline',
			componentId: 'outline',
			entry: 'bundled-project-outline',
			runtimeProfile: 'bundled',
			capabilities: ['contributions.toolbar'],
			provides: [],
			commands: [],
			dependencies: [],
		});
		expect(catalog.resolution.components[2]).toEqual({
			...outline,
			blockers: [],
			dependencies: [],
		});
		expect(entries).toHaveLength(catalog.components.length);
		for (const component of catalog.components) {
			expect(component.permissions).toEqual([]);
			expect(component.styles).toEqual([]);
			const entry = entries.find((entry) => entry.packageId === component.packageId);
			expect(entry).toMatchObject({ componentId: component.componentId, entry: component.entry });
			expect(entry?.implementation.activate).toBeTypeOf('function');
			expect(component.entry).not.toMatch(/[/:.]/);
		}
		expect(Object.isFrozen(catalog.components[1].dependencies[0])).toBe(true);
		expect(Object.isFrozen(entries)).toBe(true);
		expect(Object.isFrozen(entries[0].implementation)).toBe(true);
		expect(createBundledCatalog().catalog).not.toBe(catalog);
		expect(catalog).not.toHaveProperty('artifacts');
	});

	it('runs the actual bundled entries through reviewed execution and the real host adapters', async () => {
		const { catalog, entries } = createBundledCatalog(undefined, new ProjectOutlineSlot());
		const source = new BundledSessionSource(catalog);
		let assembly!: ReturnType<typeof createApplicationComponentHost>;
		const coordinator = new EnablementCoreCoordinator<SveltePresentation>({
			source,
			entries,
			createAssembly({ recordSetup }) {
				assembly = createApplicationComponentHost({
					bars: new BarItemRegistry(),
					views: new TabStateRegistry(),
					recordSetup,
				});
				return assembly;
			},
		});
		try {
			coordinator.openWindow('workspace', 'Workspace');
			await settle();
			expect(assembly.host.list().map((row) => row.status)).toEqual([
				'active',
				'active',
				'active',
				'active',
			]);
			function observeOutline() {
				const { instances } = coordinator.status().planning;
				return instances.find((row) => row.packageId === outline.packageId);
			}
			const initialOutline = observeOutline();
			expect(initialOutline?.status).toBe('active');
			const records = assembly.host.presentations();
			const placements = records.map((record) =>
				applicationComponentPlacementId(record.placementId),
			);
			expect(placements.sort()).toEqual([placement, outlinePlacement].sort());
			expect(Object.keys(assembly.bars.items).sort()).toEqual([placement, outlinePlacement].sort());
			expect(assembly.bars.size(placement, false)).toBe(2);
			expect(assembly.bars.size(placement, true)).toBe(1);
			expect(Object.keys(assembly.views.items)).toEqual([]);
			const oldProps = assembly.bars.items[placement].horizontal.plugin!.props as {
				formatting: FormattingService;
			};
			const snapshots: unknown[] = [];
			oldProps.formatting.subscribe((snapshot) => snapshots.push(snapshot));
			expect(snapshots).toEqual([null]);
			const disable = coordinator.review({
				kind: 'application-choice',
				component: provider,
				choice: 'disabled',
			});
			expect(disable.stops.map((row) => row.componentId)).toEqual(['toolbar', 'editor']);
			expect((await coordinator.confirm(disable, { consent: true })).write).toBe('saved-to-memory');
			expect(observeOutline()).toEqual(initialOutline);
			expect(assembly.bars.items[placement]).toBeUndefined();
			expect(assembly.bars.size(placement, false)).toBe(2);
			expect(assembly.bars.size(placement, true)).toBe(1);
			expect(() => oldProps.formatting.subscribe(() => {})).toThrow('revoked');
			expect(oldProps.formatting.execute({ viewId: 'missing', revision: 0, command: 'bold' })).toBe(
				false,
			);
			expect(
				source.read().applications.find((row) => row.packageId === consumer.packageId)?.choice,
			).toBe('enabled');
			const enable = coordinator.review({
				kind: 'application-choice',
				component: provider,
				choice: 'enabled',
			});
			await coordinator.confirm(enable, { consent: true });
			expect(assembly.host.list().every((row) => row.status === 'active')).toBe(true);
			expect(Object.keys(assembly.bars.items).sort()).toEqual([placement, outlinePlacement].sort());
			expect(assembly.bars.items[placement].horizontal.plugin!.props).not.toBe(oldProps);
			expect(source.read().source.revision).toBe(2);

			const disableOutline = coordinator.review({
				kind: 'application-choice',
				component: outline,
				choice: 'disabled',
			});
			expect(disableOutline.stops.map((row) => row.componentId)).toEqual(['outline']);
			expect((await coordinator.confirm(disableOutline, { consent: false })).write).toBe(
				'saved-to-memory',
			);
			expect(observeOutline()?.status).toBe('inactive');
			expect(assembly.bars.items[placement]).toBeDefined();
			const enableOutline = coordinator.review({
				kind: 'application-choice',
				component: outline,
				choice: 'enabled',
			});
			expect(enableOutline.starts.map((row) => row.componentId)).toEqual(['outline']);
			expect((await coordinator.confirm(enableOutline, { consent: false })).write).toBe(
				'saved-to-memory',
			);
			expect(assembly.host.list().every((row) => row.status === 'active')).toBe(true);
		} finally {
			source.close();
			await coordinator.shutdown();
		}
	});

	it('publishes the same API through alias lookup and revokes connections on the new host', () => {
		const assembly = createApplicationComponentHost({
			bars: new BarItemRegistry(),
			views: new TabStateRegistry(),
		});
		const listeners = new Set<() => void>();
		const entry = createWordProcessingFrontendEntry({
			listViews: () => [],
			activeViewId: () => null,
			subscribe(listener) {
				listeners.add(listener);
				return () => {
					listeners.delete(listener);
				};
			},
		});
		let retained: WordProcessingApi | null = null;
		try {
			assembly.host.register({
				slotId: 'provider',
				identity: { ...provider, projectOpeningId: null },
				provides: [wordProcessingApi],
				commands: [],
				dependencies: [],
				capabilities: [],
				activate: entry.activate,
			});
			assembly.host.register({
				slotId: 'consumer',
				identity: { ...consumer, projectOpeningId: null },
				commands: [],
				capabilities: [],
				dependencies: [
					{ alias: 'editor', providerSlot: 'provider', apis: [wordProcessingApi], commands: [] },
				],
				activate(context) {
					expect(context.native).toEqual({ projectFiles: null, externalLinks: null });
					retained = context.apis.get('editor', wordProcessingApi);
					retained!.subscribe(() => {});
				},
			});
			assembly.host.activate('consumer');
			expect(retained).not.toBeNull();
			expect(listeners.size).toBe(1);
			assembly.host.deactivate('provider', { cascade: true });
			expect(listeners.size).toBe(0);
			expect(() => retained!.snapshot()).toThrow();
		} finally {
			assembly.dispose();
		}
	});
});
