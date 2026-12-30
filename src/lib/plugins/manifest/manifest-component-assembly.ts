import type {
	Dispose,
	FrontendContext,
	FrontendEntry,
	ProjectReference,
} from '@writers-ide/plugins';
import { CommandComponentHost } from '../../../../packages-js/plugins/host/command-component-host';
import type {
	ComponentDescriptor,
	Dependency,
} from '../../../../packages-js/plugins/host/command-component-model';
import type { CommandDiagnostic } from '../../../../packages-js/plugins/dispatch/command-dispatcher';
import {
	captureManifestRuntimeCatalog,
	MANIFEST_RUNTIME_LIMITS,
	type ManifestRuntimeCatalog,
	type ManifestRuntimeComponent,
	type ManifestRuntimeIdentity,
	type ManifestRuntimeResolutionComponent,
} from './manifest-runtime-catalog';

export type TrustedManifestEntry<Presentation> = ManifestRuntimeIdentity & {
	readonly entry: string;
	readonly implementation: FrontendEntry<Presentation>;
};
export type ManifestEnablementChoice = ManifestRuntimeIdentity & {
	readonly projectId: string | null;
	readonly enabled: boolean;
};
type AdapterError = {
	readonly placementId: string;
	readonly runtimeId: string;
	readonly kind: string;
};
export type ManifestAssemblyBridge<Presentation> = {
	readonly host: CommandComponentHost<Presentation>;
	readonly errors?: readonly AdapterError[];
	readonly dispose: Dispose;
};
export type ManifestWindowOptions<Presentation> = {
	readonly id: string;
	readonly entries: readonly TrustedManifestEntry<Presentation>[];
	readonly choices: readonly ManifestEnablementChoice[];
	readonly createAssembly: (options: {
		diagnostics: (data: CommandDiagnostic) => void;
	}) => ManifestAssemblyBridge<Presentation>;
};
export type ManifestInstanceSnapshot = ManifestRuntimeIdentity & {
	readonly project: ProjectReference | null;
	readonly slotId?: string;
	readonly admission: 'allowed' | 'blocked';
	readonly blockers: readonly string[];
	readonly staticBlockers: ManifestRuntimeResolutionComponent['blockers'];
	readonly dependencies: ManifestRuntimeResolutionComponent['dependencies'];
	readonly runtime: NonNullable<ReturnType<CommandComponentHost['get']>> | null;
};
type Row = {
	component: ManifestRuntimeComponent;
	resolution: ManifestRuntimeResolutionComponent;
	project: ProjectReference | null;
	blockers: string[];
	slotId?: string;
};
type Opening = {
	reference: ProjectReference;
	rows: Map<string, Row>;
	closed: boolean;
	ready: boolean;
};
const key = (identity: ManifestRuntimeIdentity) =>
	JSON.stringify([identity.packageId, identity.componentId]);
const choiceKey = (identity: ManifestRuntimeIdentity, projectId: string | null) =>
	JSON.stringify([identity.packageId, identity.componentId, projectId]);

/** Private coordinator for a fixed fixture catalog, not a package loader or native authority. */
export class ManifestRuntimeCoordinator<Presentation = unknown> {
	readonly #catalog: ManifestRuntimeCatalog;
	readonly #windows = new Map<string, ManifestComponentAssembly<Presentation>>();
	#disposed = false;
	#opening = false;

	constructor(catalog: unknown, expectedCaseId: string) {
		this.#catalog = captureManifestRuntimeCatalog(catalog, expectedCaseId);
	}
	openWindow(
		options: ManifestWindowOptions<Presentation>,
	): ManifestComponentAssembly<Presentation> {
		if (this.#disposed || this.#opening) {
			throw new Error('Manifest fixture coordinator is unavailable');
		}
		if (typeof options.id !== 'string' || !options.id.trim() || this.#windows.has(options.id)) {
			throw new Error('Unique fixture window identity required');
		}
		if (this.#windows.size >= MANIFEST_RUNTIME_LIMITS.windows) {
			throw new Error('Manifest fixture window capacity exceeded');
		}
		const id = options.id;
		this.#opening = true;
		try {
			const owner = new ManifestComponentAssembly(this.#catalog, options, () =>
				this.#windows.delete(id),
			);
			this.#windows.set(id, owner);
			return owner;
		} finally {
			this.#opening = false;
		}
	}
	dispose(): void {
		if (this.#opening) {
			throw new Error('Manifest fixture coordinator is busy');
		}
		if (this.#disposed) {
			return;
		}
		// A reentrant owner disposal must not partially tear down another window.
		for (const owner of this.#windows.values()) {
			owner.assertIdle();
		}
		this.#opening = true;
		try {
			for (const owner of [...this.#windows.values()]) {
				owner.dispose();
			}
			this.#disposed = true;
		} finally {
			this.#opening = false;
		}
	}
}

/** Owns admitted slots and project openings above the existing synchronous lifecycle host. */
class ManifestComponentAssembly<Presentation = unknown> {
	readonly #catalog: ManifestRuntimeCatalog;
	readonly #components = new Map<string, ManifestRuntimeComponent>();
	readonly #resolution = new Map<string, ManifestRuntimeResolutionComponent>();
	readonly #entries = new Map<string, TrustedManifestEntry<Presentation>>();
	readonly #choices = new Map<string, boolean>();
	readonly #openings = new Map<ProjectReference, Opening>();
	readonly #listeners = new Set<(snapshot: readonly ManifestInstanceSnapshot[]) => void>();
	readonly #errors = new Set<string>();
	readonly #release: Dispose;
	readonly #assembly: ManifestAssemblyBridge<Presentation>;
	#applicationRows = new Map<string, Row>();
	#unsubscribe: Dispose = () => {};
	#latestCommand: CommandDiagnostic | null = null;
	#nextSlot = 0;
	#busy = true;
	#callbacks = 0;
	#disposed = false;

	constructor(
		catalog: ManifestRuntimeCatalog,
		options: ManifestWindowOptions<Presentation>,
		release: Dispose,
	) {
		this.#catalog = catalog;
		this.#release = release;
		for (const component of catalog.components) {
			this.#components.set(key(component), component);
		}
		for (const component of catalog.resolution.components) {
			this.#resolution.set(key(component), component);
		}
		for (const binding of options.entries) {
			const id = key(binding);
			if (
				!this.#components.has(id) ||
				this.#entries.has(id) ||
				typeof binding.entry !== 'string' ||
				typeof binding.implementation?.activate !== 'function'
			) {
				throw new Error('Invalid or duplicate trusted manifest entry');
			}
			const implementation = binding.implementation;
			const activate = implementation.activate;
			this.#entries.set(
				id,
				Object.freeze({
					packageId: binding.packageId,
					componentId: binding.componentId,
					entry: binding.entry,
					implementation: Object.freeze({
						activate: (context: FrontendContext<Presentation>) =>
							activate.call(implementation, context),
					}),
				}),
			);
		}
		for (const choice of options.choices) {
			const component = this.#components.get(key(choice));
			const id = choiceKey(choice, choice.projectId);
			if (
				!component ||
				this.#choices.has(id) ||
				typeof choice.enabled !== 'boolean' ||
				(choice.projectId !== null &&
					(typeof choice.projectId !== 'string' || !choice.projectId.trim())) ||
				(component.scope === 'application') !== (choice.projectId === null)
			) {
				throw new Error('Invalid or duplicate fixture enablement choice');
			}
			this.#choices.set(id, choice.enabled);
		}
		const rows = this.#buildRows('application', null);
		this.#checkCapacity(rows);
		this.#assembly = options.createAssembly({
			diagnostics: (data) => {
				this.#latestCommand = Object.freeze({ ...data });
				this.#notify();
			},
		});
		try {
			this.#assignSlots(rows);
			this.#applicationRows = rows;
			this.#register(rows);
			this.#unsubscribe = this.#assembly.host.subscribe(() => this.#notify());
		} catch (error) {
			try {
				this.#assembly.dispose();
			} catch (cleanup) {
				throw new AggregateError([error, cleanup], 'Window initialization and cleanup failed');
			}
			throw error;
		} finally {
			this.#busy = false;
		}
	}

	assertIdle(): void {
		if (this.#busy || this.#callbacks > 0) {
			throw new Error('Manifest component owner is busy');
		}
	}
	#mutate<T>(operation: () => T): T {
		this.assertIdle();
		if (this.#disposed) {
			throw new Error('Manifest component owner is disposed');
		}
		this.#busy = true;
		try {
			return operation();
		} finally {
			this.#busy = false;
			this.#notify();
		}
	}
	#allRows(): Row[] {
		return [
			...this.#applicationRows.values(),
			...[...this.#openings.values()].flatMap((opening) => [...opening.rows.values()]),
		];
	}
	#checkCapacity(rows: Map<string, Row>): void {
		const currentRows = this.#allRows();
		const registeredRows = currentRows.filter((row) => row.slotId !== undefined);
		const candidateRows = [...rows.values()];
		const admittedRows = candidateRows.filter((row) => row.blockers.length === 0);
		if (registeredRows.length + admittedRows.length > MANIFEST_RUNTIME_LIMITS.slotsPerWindow) {
			throw new Error('Manifest fixture slot capacity exceeded');
		}
	}
	#buildRows(scope: ManifestRuntimeComponent['scope'], projectId: string | null): Map<string, Row> {
		const rows = new Map<string, Row>();
		for (const component of this.#catalog.components) {
			if (component.scope !== scope) {
				continue;
			}
			const choice = this.#choices.get(choiceKey(component, projectId));
			if (choice === undefined) {
				throw new Error('An explicit fixture enablement choice is required for every instance');
			}
			const resolution = this.#resolution.get(key(component))!;
			const blockers = resolution.blockers.map((value) => `static:${value.code}`);
			if (!choice) {
				blockers.push('disabled');
			}
			const binding = this.#entries.get(key(component));
			if (!binding || binding.entry !== component.entry) {
				blockers.push('trusted-entry-unavailable');
			}
			if (component.permissions.length > 0) {
				blockers.push('native-services-unavailable');
			}
			if (component.styles.length > 0) {
				blockers.push('stylesheet-loading-unavailable');
			}
			rows.set(key(component), { component, resolution, project: null, blockers });
		}
		// The real resolver supplies eligible definitions in required-provider-first order.
		for (const identity of this.#catalog.resolution.requiredOrder) {
			const row = rows.get(key(identity));
			if (!row || row.blockers.length > 0) {
				continue;
			}
			for (const dependency of row.component.dependencies) {
				if (dependency.optional) {
					continue;
				}
				const resolved = row.resolution.dependencies.find(
					(value) => value.alias === dependency.alias,
				)!;
				const provider =
					resolved.binding === 'same-window'
						? (scope === 'application' ? rows : this.#applicationRows).get(key(dependency.provider))
						: resolved.binding === 'same-project-opening'
							? rows.get(key(dependency.provider))
							: undefined;
				if (!provider || provider.blockers.length > 0) {
					row.blockers.push(`required-provider-unavailable:${dependency.alias}`);
				}
			}
		}
		return rows;
	}
	#assignSlots(rows: Map<string, Row>): void {
		for (const row of rows.values()) {
			if (row.blockers.length > 0) {
				continue;
			}
			if (!Number.isSafeInteger(this.#nextSlot)) {
				throw new Error('Manifest slot identity exhausted');
			}
			row.slotId = `manifest-${this.#nextSlot}`;
			this.#nextSlot++;
		}
	}
	#descriptor(row: Row, rows: Map<string, Row>): ComponentDescriptor<Presentation> {
		const bindDependency = (
			dependency: ManifestRuntimeComponent['dependencies'][number],
		): Dependency => {
			const resolved = row.resolution.dependencies.find(
				(value) => value.alias === dependency.alias,
			)!;
			const common = {
				alias: dependency.alias,
				apis: dependency.apis,
				commands: dependency.commands,
			};
			const unavailable = (): Dependency => ({
				...common,
				binding: 'unavailable',
				declaredBinding: dependency.binding,
				provider: dependency.provider,
				optional: true,
			});
			if (dependency.optional && (resolved.issues.length > 0 || resolved.binding === null)) {
				return unavailable();
			}
			if (resolved.binding === 'selected-project-lease') {
				return {
					...common,
					binding: 'selected-project',
					provider: dependency.provider,
					optional: true,
				};
			}
			const provider =
				resolved.binding === 'same-window'
					? (row.component.scope === 'application' ? rows : this.#applicationRows).get(
							key(dependency.provider),
						)
					: rows.get(key(dependency.provider));
			if (!provider?.slotId) {
				if (dependency.optional) {
					return unavailable();
				}
				throw new Error('Required provider escaped manifest admission');
			}
			return {
				...common,
				binding: 'instance',
				providerSlot: provider.slotId,
				optional: dependency.optional,
			};
		};
		const dependencies = row.component.dependencies.map(bindDependency);
		return {
			slotId: row.slotId!,
			identity: {
				packageId: row.component.packageId,
				componentId: row.component.componentId,
				projectOpeningId: row.project?.openingId ?? null,
			},
			provides: row.component.provides,
			commands: row.component.commands,
			dependencies,
			capabilities: row.component.capabilities,
			activate: this.#entries.get(key(row.component))!.implementation.activate,
		};
	}
	#register(rows: Map<string, Row>): void {
		for (const row of rows.values()) {
			if (row.slotId) {
				this.#assembly.host.register(this.#descriptor(row, rows));
			}
		}
	}

	openProject(id: string, name: string): ProjectReference {
		return this.#mutate(() => {
			if (this.#openings.size >= MANIFEST_RUNTIME_LIMITS.projectsPerWindow) {
				throw new Error('Manifest fixture project capacity exceeded');
			}
			if ([...this.#openings.values()].some((opening) => opening.reference.id === id)) {
				throw new Error('Project is already owned by this window');
			}
			const rows = this.#buildRows('project', id);
			this.#checkCapacity(rows);
			const reference = this.#assembly.host.openProject(id, name);
			const opening: Opening = { reference, rows, closed: false, ready: false };
			this.#openings.set(reference, opening);
			try {
				for (const row of rows.values()) {
					row.project = reference;
				}
				this.#assignSlots(rows);
				this.#register(rows);
				opening.ready = true;
			} catch (error) {
				try {
					this.#retire(opening);
				} catch (cleanup) {
					this.#errors.add('project-opening-rollback-failed');
					throw new AggregateError([error, cleanup], 'Project opening and rollback failed');
				}
				throw error;
			}
			return reference;
		});
	}
	#opening(reference: ProjectReference): Opening {
		const opening = this.#openings.get(reference);
		if (!opening) {
			throw new Error('Project reference is foreign or stale');
		}
		return opening;
	}
	#retire(opening: Opening): void {
		opening.ready = false;
		if (!opening.closed) {
			this.#assembly.host.closeProject(opening.reference);
			opening.closed = true;
		}
		for (const row of opening.rows.values()) {
			if (row.slotId && this.#assembly.host.get(row.slotId)) {
				this.#assembly.host.unregister(row.slotId);
			}
		}
		this.#openings.delete(opening.reference);
	}
	closeProject(reference: ProjectReference): void {
		this.#mutate(() => this.#retire(this.#opening(reference)));
	}
	selectProject(reference: ProjectReference | null): void {
		this.#mutate(() => {
			if (reference && !this.#opening(reference).ready) {
				throw new Error('Project opening is not ready');
			}
			this.#assembly.host.selectProject(reference);
		});
	}
	#row(identity: ManifestRuntimeIdentity, project: ProjectReference | null): Row {
		const opening = project === null ? undefined : this.#opening(project);
		if (opening && !opening.ready) {
			throw new Error('Project opening is not ready');
		}
		const row = (opening?.rows ?? this.#applicationRows).get(key(identity));
		if (!row) {
			throw new Error('Component instance is not owned by this window');
		}
		if (!row.slotId) {
			throw new Error(`Component is not admitted: ${row.blockers.join(', ')}`);
		}
		return row;
	}
	activate(
		identity: ManifestRuntimeIdentity,
		project: ProjectReference | null,
	): ManifestInstanceSnapshot {
		return this.#mutate(() => {
			const row = this.#row(identity, project);
			this.#assembly.host.activate(row.slotId!);
			return this.#snapshot(row);
		});
	}
	planDeactivation(
		identity: ManifestRuntimeIdentity,
		project: ProjectReference | null,
	): readonly string[] {
		const row = this.#row(identity, project);
		return this.#assembly.host.planDeactivation(row.slotId!);
	}
	deactivate(
		identity: ManifestRuntimeIdentity,
		project: ProjectReference | null,
		options: { readonly cascade?: boolean } = {},
	): void {
		this.#mutate(() =>
			this.#assembly.host.deactivate(this.#row(identity, project).slotId!, options),
		);
	}
	#snapshot(row: Row): ManifestInstanceSnapshot {
		const ready = row.project === null || this.#openings.get(row.project)?.ready === true;
		return Object.freeze({
			packageId: row.component.packageId,
			componentId: row.component.componentId,
			project: row.project,
			slotId: row.slotId,
			admission: ready && row.slotId ? 'allowed' : 'blocked',
			blockers: Object.freeze([...row.blockers, ...(ready ? [] : ['project-opening-not-ready'])]),
			staticBlockers: row.resolution.blockers,
			dependencies: row.resolution.dependencies,
			runtime: (row.slotId ? this.#assembly.host.get(row.slotId) : undefined) ?? null,
		});
	}
	list(): readonly ManifestInstanceSnapshot[] {
		return Object.freeze(this.#allRows().map((row) => this.#snapshot(row)));
	}
	diagnostics() {
		const adapters = (this.#assembly.errors ?? []).map(({ placementId, runtimeId, kind }) =>
			Object.freeze({ placementId, runtimeId, kind }),
		);
		return Object.freeze({
			owner: Object.freeze([...this.#errors]),
			command: this.#latestCommand,
			adapters: Object.freeze(adapters),
		});
	}
	#deliver(
		listener: (snapshot: readonly ManifestInstanceSnapshot[]) => void,
		snapshot: readonly ManifestInstanceSnapshot[],
	): void {
		this.#callbacks++;
		try {
			const result = listener(snapshot);
			void Promise.resolve(result).catch(() => this.#errors.add('snapshot-listener-failed'));
		} catch {
			this.#errors.add('snapshot-listener-failed');
		} finally {
			this.#callbacks--;
		}
	}
	#notify(): void {
		if (this.#busy || this.#disposed) {
			return;
		}
		const snapshot = this.list();
		for (const listener of [...this.#listeners]) {
			if (this.#listeners.has(listener)) {
				this.#deliver(listener, snapshot);
			}
		}
	}
	subscribe(listener: (snapshot: readonly ManifestInstanceSnapshot[]) => void): Dispose {
		if (this.#disposed || typeof listener !== 'function') {
			throw new Error('A live owner and snapshot listener are required');
		}
		const subscription = (snapshot: readonly ManifestInstanceSnapshot[]) => listener(snapshot);
		this.#listeners.add(subscription);
		this.#deliver(subscription, this.list());
		return () => {
			this.#listeners.delete(subscription);
		};
	}
	dispose(): void {
		this.assertIdle();
		if (this.#disposed) {
			return;
		}
		this.#busy = true;
		try {
			this.#assembly.dispose();
			this.#unsubscribe();
			this.#applicationRows.clear();
			this.#openings.clear();
			this.#disposed = true;
			this.#listeners.clear();
			this.#release();
		} finally {
			this.#busy = false;
		}
	}
}
