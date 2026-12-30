import type {
	FrontendContext,
	FrontendEntry,
	ProjectApiConnection,
	ProjectReference,
} from '@writers-ide/plugins';
import type { SveltePresentation } from '@writers-ide/plugins/svelte';
import { createApplicationComponentHost } from '$lib/plugins/host/application-component-host.svelte';
import {
	ManifestRuntimeCoordinator,
	type TrustedManifestEntry,
	type ManifestEnablementChoice,
} from '$lib/plugins/manifest/manifest-component-assembly';
import { parseManifestRuntimeCatalog } from '$lib/plugins/manifest/manifest-runtime-catalog';
import * as services from '../../../tooling/manifest-runtime/fixtures/packages/services/entry.js';
import * as consumers from '../../../tooling/manifest-runtime/fixtures/packages/consumers/entry.js';
import * as blocked from '../../../tooling/manifest-runtime/fixtures/packages/blocked/entry.js';
import * as extras from '../../../tooling/manifest-runtime/fixtures/packages/extras/entry.js';
import bytes from 'virtual:manifest-runtime-catalog';

const trusted = [
	['services', 'editor', services],
	['services', 'global', services],
	['consumers', 'consumer', consumers],
	['consumers', 'panel', consumers],
	['blocked', 'unsupported', blocked],
	['blocked', 'restricted', blocked],
	['extras', 'styled', extras],
	['extras', 'healthy', extras],
] as const;
const readApi = { id: 'fixture/read', major: 1 };
const globalApi = { id: 'fixture/global', major: 1 };
const stringSchema = {
	'~standard': {
		version: 1 as const,
		vendor: 'manifest-runtime-browser',
		validate: (value: unknown) =>
			typeof value === 'string' ? { value } : { issues: [{ message: 'Expected string' }] },
		types: undefined as { input: string; output: string } | undefined,
	},
};
const readCommand = {
	id: 'fixture/read-command',
	major: 1,
	args: stringSchema,
	result: stringSchema,
};
const identity = (pkg: string, componentId: string) => ({
	packageId: `@fixture/${pkg}`,
	componentId,
});

export function createFixture(disableSecondEditor: boolean) {
	const catalog = parseManifestRuntimeCatalog(bytes, 'manifest-runtime-v1');
	const coordinator = new ManifestRuntimeCoordinator<SveltePresentation>(
		catalog,
		'manifest-runtime-v1',
	);
	const contexts = new Map<string, FrontendContext<SveltePresentation>>();
	const callbacks: Record<string, number> = {};
	const events: string[] = [];
	const leases = new Map<string, ProjectApiConnection>();
	const availability: boolean[] = [];
	const selections: (string | null)[] = [];
	let notifications = 0;
	let disposed = false;
	const contextKey = (component: string, project: ProjectReference | null) =>
		`${component}:${project?.openingId ?? 'application'}`;
	const entries: TrustedManifestEntry<SveltePresentation>[] = trusted.map(
		([pkg, componentId, implementation]) => ({
			...identity(pkg, componentId),
			entry: 'entry.js',
			implementation: {
				activate(context) {
					const key = `${pkg}/${componentId}:${context.project?.id ?? 'application'}`;
					callbacks[key] = (callbacks[key] ?? 0) + 1;
					events.push(`activate:${key}`);
					contexts.set(contextKey(componentId, context.project), context);
					context.own(() => events.push(`cleanup:${key}`));
					return (implementation as FrontendEntry<SveltePresentation>).activate(context);
				},
			},
		}),
	);
	const choices: ManifestEnablementChoice[] = catalog.components.flatMap((component) =>
		(component.scope === 'application' ? [null] : ['first', 'second']).map((projectId) => ({
			packageId: component.packageId,
			componentId: component.componentId,
			projectId,
			enabled: !(
				disableSecondEditor &&
				component.componentId === 'editor' &&
				projectId === 'second'
			),
		})),
	);
	const owner = coordinator.openWindow({
		id: 'browser-window',
		entries,
		choices,
		createAssembly: ({ diagnostics }) => createApplicationComponentHost({ diagnostics }),
	});
	const projects = new Map<string, ProjectReference>();
	const unsubscribe = owner.subscribe(() => {
		notifications++;
	});
	function project(id: string | null): ProjectReference | null {
		if (id === null) {
			return null;
		}
		const ref = projects.get(id);
		if (!ref) {
			throw new Error(`Project is not open: ${id}`);
		}
		return ref;
	}
	function context(component: string, id: string | null) {
		const value = contexts.get(contextKey(component, project(id)));
		if (!value) {
			throw new Error(`No retained context: ${component}/${id}`);
		}
		return value;
	}
	function lease(name: string) {
		const value = leases.get(name);
		if (!value) {
			throw new Error(`No lease: ${name}`);
		}
		return value;
	}
	return {
		open(id: string) {
			const ref = owner.openProject(id, id);
			projects.set(id, ref);
			return ref;
		},
		select(id: string | null) {
			owner.selectProject(project(id));
		},
		close(id: string) {
			const ref = project(id)!;
			owner.closeProject(ref);
			projects.delete(id);
			return ref;
		},
		activate(pkg: string, component: string, id: string | null) {
			return owner.activate(identity(pkg, component), project(id));
		},
		plan(pkg: string, component: string, id: string | null) {
			return owner.planDeactivation(identity(pkg, component), project(id));
		},
		deactivate(pkg: string, component: string, id: string | null, cascade = false) {
			owner.deactivate(identity(pkg, component), project(id), { cascade });
		},
		read(id: string) {
			return (
				context('consumer', id).apis.get<{ read(): string }>('editor', readApi)?.read() ?? null
			);
		},
		execute(id: string, value: string) {
			return context('consumer', id).commands.execute('editor', 'read', readCommand, value);
		},
		connect(name: string, id: string) {
			const panel = context('panel', null);
			leases.set(name, panel.projects!.connect(project(id)!));
		},
		watch(name: string) {
			lease(name).commands.subscribeAvailability('selected', 'read', readCommand, (value) => {
				availability.push(value);
			});
			context('panel', null).projects!.subscribeSelected((ref) =>
				selections.push(ref?.openingId ?? null),
			);
		},
		leaseRead(name: string) {
			return lease(name).get<{ read(): string }>('selected', readApi)?.read() ?? null;
		},
		leaseExecute(name: string, value: string) {
			return lease(name).commands.execute('selected', 'read', readCommand, value);
		},
		leaseAborted(name: string) {
			return lease(name).signal.aborted;
		},
		wrongVersion() {
			return context('panel', null).apis.get('wrong-version', globalApi);
		},
		probeUnavailableRoutes() {
			const panel = context('panel', null);
			const rejected = (callback: () => unknown) => {
				try {
					callback();
					return false;
				} catch {
					return true;
				}
			};
			// The other unavailable aliases declare no contracts. They must stay declared,
			// but must not gain undeclared APIs or permit the wrong access route.
			return {
				rootSelected: rejected(() => panel.apis.get('selected', readApi)),
				leaseInstance: rejected(() => lease('first').get('wrong-version', globalApi)),
				wrongScope: rejected(() => panel.apis.get('wrong-scope', readApi)),
				selectedApplication: rejected(() => lease('first').get('selected-application', globalApi)),
				missing: rejected(() => panel.apis.get('missing', readApi)),
			};
		},
		summary() {
			return {
				caseId: catalog.caseId,
				packages: catalog.packages.length,
				definitions: catalog.components.length,
				rows: owner.list(),
				callbacks: { ...callbacks },
				events: [...events],
				availability: [...availability],
				selections: [...selections],
				notifications,
				disposed,
				diagnostics: owner.diagnostics(),
				contexts: [...contexts.values()].map((ctx) => ({
					identity: ctx.identity,
					project: ctx.project,
					aborted: ctx.signal.aborted,
					native: ctx.native,
				})),
			};
		},
		dispose() {
			if (!disposed) {
				unsubscribe();
				owner.dispose();
				coordinator.dispose();
				projects.clear();
				disposed = true;
			}
		},
	};
}

export type ManifestBrowserFixture = ReturnType<typeof createFixture>;
declare global {
	interface Window {
		manifestFixture: ManifestBrowserFixture;
	}
}
