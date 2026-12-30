import type { FrontendContext, ProjectReference } from '@writers-ide/plugins';
import { defineSveltePresentation, type SveltePresentation } from '@writers-ide/plugins/svelte';
import { EnablementLiveCoordinator } from '$lib/plugins/enablement/live/enablement-live';
import { EnablementLiveSource } from '$lib/plugins/enablement/live/enablement-live-source';
import {
	createApplicationComponentHost,
	applicationComponentPlacementId,
} from '$lib/plugins/host/application-component-host.svelte';
import { BarItemRegistry } from '$lib/editor/state/docking/bar-item-registry.svelte';
import { TabStateRegistry } from '$lib/editor/state/tabs/tab-state-registry.svelte';
import { createDocument } from './document';
import Document from './Document.svelte';
import Tools from './Tools.svelte';
import { caseId, identity, input } from './input';

function barrier() {
	let release!: () => void;
	const promise = new Promise<void>((resolve) => {
		release = resolve;
	});
	return { promise, release };
}

export function createFixture() {
	const source = new EnablementLiveSource(input(), caseId);
	const assemblies = new Map<string, ReturnType<typeof createApplicationComponentHost>>();
	const projects = new Map<string, ProjectReference>();
	const documents = new Map<string, ReturnType<typeof createDocument>>();
	const contexts = new Map<string, FrontendContext<SveltePresentation>>();
	const placements = $state<
		{ windowId: string; id: string; kind: 'toolbar' | 'view'; projectId: string }[]
	>([]);
	let failProvider = false;
	let omitPublication = false;
	let execution: ReturnType<typeof barrier> | null = null;
	let delivery: ReturnType<typeof barrier> | null = null;
	const attempts = new Map<string, number>();
	const coordinator = new EnablementLiveCoordinator<SveltePresentation>({
		source,
		entries: input().catalog.components.map((component) => ({
			...identity(component.componentId),
			entry: component.entry,
			implementation: { activate },
		})),
		createAssembly({ windowId, recordSetup, diagnostics }) {
			const assembly = createApplicationComponentHost({
				bars: new BarItemRegistry(),
				views: new TabStateRegistry(),
				recordSetup,
				diagnostics,
			});
			assemblies.set(windowId, assembly);
			return assembly;
		},
	});
	function activate(context: FrontendContext<SveltePresentation>) {
		const { componentId, activationId } = context.identity;
		attempts.set(componentId, (attempts.get(componentId) ?? 0) + 1);
		if (componentId === 'provider') {
			if (failProvider) {
				throw new Error('Fixture provider setup failure');
			}
			if (!omitPublication) {
				context.apis.provide({ id: 'fixture/value', major: 1 }, () => ({
					read: () => activationId,
				}));
			}
		}
		contexts.set(activationId, context);
		context.own(() => contexts.delete(activationId));
		if (componentId === 'independent') {
			const key = context.project!.openingId;
			let document = documents.get(key);
			if (!document) {
				document = createDocument();
				documents.set(key, document);
			}
			const label = `Manuscript ${key}`;
			context.contributions.view({
				id: 'manuscript',
				name: label,
				presentation: defineSveltePresentation(Document, { document, label }),
			});
			const presentation = defineSveltePresentation(Tools, { label });
			context.contributions.toolbar({
				id: 'tools',
				name: label,
				horizontal: { presentation, size: 1 },
				vertical: { presentation, size: 2 },
			});
		}
	}
	for (const windowId of ['w1', 'w2']) {
		coordinator.openWindow(windowId, `Logical ${windowId}`);
		for (const projectId of windowId === 'w1' ? ['a', 'b'] : ['a']) {
			projects.set(`${windowId}:${projectId}`, coordinator.openProject(windowId, projectId));
		}
		coordinator.selectProject(windowId, projects.get(`${windowId}:a`)!.openingId);
	}
	function capturePlacements() {
		for (const [windowId, assembly] of assemblies) {
			for (const record of assembly.host.presentations()) {
				const id = applicationComponentPlacementId(record.placementId);
				if (!placements.some((row) => row.windowId === windowId && row.id === id)) {
					placements.push({ windowId, id, kind: record.kind, projectId: record.project!.id });
				}
			}
		}
	}
	return {
		source,
		coordinator,
		assemblies,
		projects,
		placements,
		capturePlacements,
		select(windowId: string, projectId: string) {
			coordinator.selectProject(windowId, projects.get(`${windowId}:${projectId}`)!.openingId);
		},
		fail(value: boolean) {
			failProvider = value;
		},
		omit(value: boolean) {
			omitPublication = value;
		},
		prerequisite(blocked: boolean) {
			source.setPrerequisites(
				{ ...identity('provider'), projectId: null },
				blocked ? ['permission'] : [],
			);
		},
		hold() {
			const nextExecution = barrier();
			const nextDelivery = barrier();
			source.nextWrite({ execution: nextExecution.promise, delivery: nextDelivery.promise });
			execution?.release();
			delivery?.release();
			execution = nextExecution;
			delivery = nextDelivery;
		},
		releaseExecution() {
			execution?.release();
			execution = null;
		},
		releaseDelivery() {
			delivery?.release();
			delivery = null;
		},
		probe() {
			const instances = coordinator.snapshot().planning.instances;
			return {
				attempts: Object.fromEntries(attempts),
				optional: instances
					.filter((row) => row.componentId === 'optional')
					.map((row) => ({
						...row,
						value: row.activationId
							? (contexts
									.get(row.activationId)
									?.apis.get<{ read(): string }>('provider', { id: 'fixture/value', major: 1 })
									?.read() ?? null)
							: null,
					})),
				adapters: [...assemblies].map(([windowId, assembly]) => ({
					windowId,
					errors: assembly.errors.length,
					registered: assembly.host.list().length,
				})),
			};
		},
		async shutdown() {
			execution?.release();
			delivery?.release();
			await coordinator.shutdown();
		},
	};
}
export type LiveFixture = ReturnType<typeof createFixture>;
