import type { ProjectReference } from '@writers-ide/plugins';
import type { SetupObservation } from '../../../../../packages-js/plugins/host/command-component-host';
import type {
	ComponentDescriptor,
	Dependency,
} from '../../../../../packages-js/plugins/host/command-component-model';
import type {
	ManifestAssemblyBridge,
	TrustedManifestEntry,
} from '../../manifest/manifest-component-assembly';
import type {
	ManifestRuntimeComponent,
	ManifestRuntimeDependency,
	ManifestRuntimeResolutionComponent,
} from '../../manifest/manifest-runtime-catalog';
import { componentKey, type EnablementInstance, type PlanningCatalog } from '../planner/model';

export type LiveRow = {
	component: ManifestRuntimeComponent;
	project: ProjectReference | null;
	slotId: string;
	registered: boolean;
	blocked: boolean;
	setup: 'not-run' | 'succeeded' | 'failed';
	attemptId: string | null;
	stopActivation: string | null;
};

/** One fixed-catalog logical window. Reserved identities outlive ordinary toggles. */
export class EnablementLiveWindow<Presentation> {
	readonly rows: LiveRow[] = [];
	readonly openings = new Map<string, ProjectReference>();
	readonly #closedOpenings = new Set<string>();
	readonly #cleanupOpenings = new Set<string>();
	readonly bridge: ManifestAssemblyBridge<Presentation>;
	ready = false;
	generation = 0;
	#initialized = false;
	#disposing = false;
	#disposed = false;
	#observationFault = false;
	#nextSlot = 0;
	#unsubscribe: (() => void) | null = null;
	#facts = '';
	#missing = '[]';
	constructor(
		readonly id: string,
		readonly name: string,
		readonly catalog: PlanningCatalog,
		readonly entries: readonly TrustedManifestEntry<Presentation>[],
		create: (
			record: (observation: SetupObservation) => void,
		) => ManifestAssemblyBridge<Presentation>,
		readonly changed: (external: boolean) => void,
		readonly limits = { slotsPerWindow: 16, openingsPerWindow: 2 },
	) {
		this.bridge = create((observation) => this.record(observation));
		this.#reserveRows('application', null);
	}
	initialize(): void {
		try {
			this.#unsubscribe = this.bridge.host.subscribeInvalidation(() => this.#observeStatus());
			if (this.#observationFault) {
				throw new Error('Status observation unavailable');
			}
			this.#registerRows(this.rows);
			if (this.#observationFault) {
				throw new Error('Status observation unavailable');
			}
			this.#initialized = true;
			this.ready = true;
		} catch (error) {
			this.ready = false;
			throw error;
		}
	}
	#observeStatus(): void {
		try {
			this.#captureStatus();
		} catch {
			this.#observationFault = true;
			this.ready = false;
			this.generation++;
			// Host observer delivery isolates exceptions. Preserve the coordination fault ourselves.
			try {
				this.changed(true);
			} catch {
				/* Admission remains closed even if notification fails. */
			}
		}
	}
	#captureStatus(): void {
		const snapshots = this.bridge.host.list();
		const facts = snapshots.map(({ slotId, status, instanceId }) => ({
			slotId,
			status,
			instanceId,
			missing: this.bridge.host.unavailableRequiredPublications(slotId),
		}));
		const signature = JSON.stringify(facts);
		if (signature === this.#facts) {
			return;
		}
		this.#facts = signature;
		const missingRows = facts.filter((row) => row.missing.length > 0);
		const missingFacts = missingRows.map(({ slotId, missing }) => ({ slotId, missing }));
		const missing = JSON.stringify(missingFacts);
		const publicationTransition = missing !== this.#missing;
		this.#missing = missing;
		this.generation++;
		this.changed(publicationTransition);
	}
	#dependency(
		row: LiveRow,
		resolution: ManifestRuntimeResolutionComponent,
		dependency: ManifestRuntimeDependency,
	): Dependency {
		const resolved = resolution.dependencies.find((value) => value.alias === dependency.alias)!;
		const common = {
			alias: dependency.alias,
			apis: dependency.apis,
			commands: dependency.commands,
		};
		if (resolved.issues.length || resolved.binding === null) {
			return {
				...common,
				binding: 'unavailable',
				declaredBinding: dependency.binding,
				provider: dependency.provider,
				optional: true,
			};
		}
		if (resolved.binding === 'selected-project-lease') {
			return {
				...common,
				binding: 'selected-project',
				provider: dependency.provider,
				optional: true,
			};
		}
		const provider = this.rows.find(
			(candidate) =>
				componentKey(candidate.component) === componentKey(dependency.provider) &&
				(resolved.binding === 'same-window'
					? candidate.project === null
					: candidate.project === row.project),
		);
		if (!provider) {
			throw new Error('Incomplete required slot reservation');
		}
		return {
			...common,
			binding: 'instance',
			providerSlot: provider.slotId,
			optional: dependency.optional,
		};
	}
	record(observation: SetupObservation): void {
		const row = this.rows.find((value) => value.slotId === observation.slotId);
		if (!row) {
			this.ready = false;
			throw new Error('Unknown setup slot');
		}
		row.attemptId = observation.attemptId;
		if (observation.phase !== 'entered') {
			row.setup = observation.phase;
			if (observation.phase === 'succeeded') {
				row.blocked = false;
			}
		}
		this.generation++;
		this.changed(false);
	}
	#reserveRows(scope: 'application' | 'project', project: ProjectReference | null): LiveRow[] {
		const components = this.catalog.components.filter((component) => component.scope === scope);
		if (
			this.rows.length + components.length > this.limits.slotsPerWindow ||
			!Number.isSafeInteger(this.#nextSlot + components.length)
		) {
			throw new Error('Slot capacity');
		}
		const added: LiveRow[] = components.map((component) => ({
			component,
			project,
			slotId: `live-${this.#nextSlot++}`,
			registered: false,
			blocked: false,
			setup: 'not-run',
			attemptId: null,
			stopActivation: null,
		}));
		this.rows.push(...added);
		return added;
	}
	addRows(scope: 'application' | 'project', project: ProjectReference | null): void {
		const added = this.#reserveRows(scope, project);
		this.#registerRows(added);
	}
	#registerRows(rows: readonly LiveRow[]): void {
		for (const row of rows) {
			const resolution = this.catalog.resolution.components.find(
				(value) => componentKey(value) === componentKey(row.component),
			)!;
			const entry = this.entries.find(
				(value) =>
					componentKey(value) === componentKey(row.component) &&
					value.entry === row.component.entry,
			);
			if (
				!entry ||
				resolution.blockers.length ||
				row.component.permissions.length ||
				row.component.styles.length
			) {
				continue;
			}
			const dependencies = row.component.dependencies.map((dependency) =>
				this.#dependency(row, resolution, dependency),
			);
			const descriptor: ComponentDescriptor<Presentation> = {
				slotId: row.slotId,
				identity: {
					packageId: row.component.packageId,
					componentId: row.component.componentId,
					projectOpeningId: row.project?.openingId ?? null,
				},
				provides: row.component.provides,
				commands: row.component.commands,
				capabilities: row.component.capabilities,
				dependencies,
				activate: entry.implementation.activate,
			};
			this.bridge.host.register(descriptor);
			row.registered = true;
		}
	}
	open(id: string, name: string): ProjectReference {
		if (
			!this.ready ||
			this.openings.size >= this.limits.openingsPerWindow ||
			[...this.openings.values()].some((value) => value.id === id)
		) {
			throw new Error('Opening unavailable or capacity');
		}
		const reference = this.bridge.host.openProject(id, name);
		this.openings.set(reference.openingId, reference);
		try {
			this.addRows('project', reference);
		} catch (error) {
			try {
				this.close(reference.openingId);
			} catch {
				this.ready = false;
			}
			throw error;
		}
		this.generation++;
		return reference;
	}
	close(openingId: string): void {
		const reference = this.openings.get(openingId);
		if (!reference) {
			throw new Error('Stale opening');
		}
		const owned = this.rows.filter((row) => row.project === reference);
		const cleanupPending = this.#cleanupOpenings.has(openingId);
		this.#cleanupOpenings.add(openingId);
		this.ready = false;
		try {
			if (!this.#closedOpenings.has(openingId)) {
				const live = cleanupPending ? this.bridge.host.projectReference(openingId) : reference;
				if (live !== undefined) {
					if (live !== reference) {
						throw new Error('Project opening ownership changed');
					}
					this.bridge.host.closeProject(reference);
				}
				this.#closedOpenings.add(openingId);
			}
			for (const row of owned) {
				if (this.bridge.host.get(row.slotId)) {
					this.bridge.host.unregister(row.slotId);
					row.registered = false;
				}
			}
		} catch (error) {
			this.ready = false;
			throw error;
		}
		for (const row of owned) {
			this.rows.splice(this.rows.indexOf(row), 1);
		}
		this.openings.delete(openingId);
		this.#closedOpenings.delete(openingId);
		this.#cleanupOpenings.delete(openingId);
		this.ready =
			this.#initialized &&
			!this.#disposing &&
			!this.#observationFault &&
			this.#cleanupOpenings.size === 0;
		this.generation++;
	}
	instances(): EnablementInstance[] {
		return this.rows.map((row) => {
			const runtime = this.bridge.host.get(row.slotId);
			const publications = runtime
				? this.bridge.host.unavailableRequiredPublications(row.slotId)
				: [];
			return {
				packageId: row.component.packageId,
				componentId: row.component.componentId,
				projectId: row.project?.id ?? null,
				windowId: this.id,
				openingId: row.project?.openingId ?? null,
				status:
					runtime?.status === 'active' ? 'active' : row.setup === 'failed' ? 'failed' : 'inactive',
				activationId: runtime?.status === 'active' ? (runtime.instanceId ?? null) : null,
				history: { blocked: row.blocked, setup: row.setup },
				unavailableRequiredPublications: publications.map(({ alias, activationId }) => ({
					alias,
					activationId,
				})),
			};
		});
	}
	dispose(): void {
		if (this.#disposed) {
			return;
		}
		this.#disposing = true;
		this.ready = false;
		try {
			for (const openingId of this.openings.keys()) {
				this.close(openingId);
			}
			for (const row of this.rows) {
				if (this.bridge.host.get(row.slotId)) {
					this.bridge.host.unregister(row.slotId, { cascade: true });
					row.registered = false;
				}
			}
			this.#unsubscribe?.();
			this.#unsubscribe = null;
			this.bridge.dispose();
			this.#disposed = true;
			this.rows.length = 0;
		} finally {
			this.ready = false;
		}
	}
}
