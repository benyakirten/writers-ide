import { describe, expect, it } from 'vitest';
import { flushSync } from 'svelte';
import type { SveltePresentation } from '@writers-ide/plugins/svelte';
import { wordProcessingApi, type WordProcessingApi } from '@writers-ide/word-processing';
import { BarItemRegistry } from '../editor/state/bar-item-registry.svelte';
import { TabStateRegistry } from '../editor/state/tab-state-registry.svelte';
import { createWordProcessingFrontendEntry } from '../editor/prosemirror/word-processing.svelte';
import type { FormattingService } from '../editor/prosemirror/menu/basic/contracts';
import {
	createApplicationComponentHost,
	applicationComponentPlacementId,
} from './application-component-host.svelte';
import { createBundledCatalog } from './bundled-catalog';
import { BundledSessionSource } from './bundled-session-source';
import { EnablementCoreCoordinator } from './enablement-core';
import {
	BUNDLED_WORD_PROCESSING_IDENTITY as provider,
	BUNDLED_BASIC_MENU_IDENTITY as consumer,
	BUNDLED_BASIC_MENU_PLACEMENT_ID as placement,
} from './bundled-identities';

async function settle(): Promise<void> {
	for (let index = 0; index < 12; index++) {
		await Promise.resolve();
	}
	flushSync();
}

describe('static bundled catalog and frontend entries', () => {
	it('captures a frozen fixed graph once per owner with static entry labels and matching callbacks', () => {
		const { catalog, entries } = createBundledCatalog();
		expect(catalog.packages.map((row) => row.version)).toEqual(['0.1.0', '0.1.0']);
		expect(catalog.resolution.requiredOrder).toEqual([provider, consumer]);
		expect(catalog.components.map((row) => row.displayName)).toEqual([
			'Editor integration',
			'Basic Menu',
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
		const { catalog, entries } = createBundledCatalog();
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
			expect(assembly.host.list().map((row) => row.status)).toEqual(['active', 'active']);
			const records = assembly.host.presentations();
			expect(records).toHaveLength(1);
			expect(applicationComponentPlacementId(records[0].placementId)).toBe(placement);
			expect(Object.keys(assembly.bars.items)).toEqual([placement]);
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
			expect(Object.keys(assembly.bars.items)).toEqual([placement]);
			expect(assembly.bars.items[placement].horizontal.plugin!.props).not.toBe(oldProps);
			expect(source.read().source.revision).toBe(2);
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
