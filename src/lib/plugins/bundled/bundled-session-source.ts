import {
	captureBundledPlanningSnapshot,
	type BundledPlanningSnapshot,
	type EnablementSource,
	type LiveSourceEvent,
	type LiveWriteAdmission,
	type PlanningCatalog,
} from '../enablement/core/enablement-core';
import { isBundledPlanningCatalog } from '../enablement/core/enablement-core-catalog';
import type { EnablementChoiceChange } from '../enablement/planner/model';

function dataRecord(input: unknown, fields: readonly string[]): Record<string, unknown> {
	if (input === null || typeof input !== 'object') {
		throw new Error('Invalid session write record');
	}
	const keys = Reflect.ownKeys(input);
	if (keys.length !== fields.length || keys.some((key) => !fields.includes(String(key)))) {
		throw new Error('Unexpected session write fields');
	}
	const result: Record<string, unknown> = Object.create(null);
	for (const field of fields) {
		const descriptor = Object.getOwnPropertyDescriptor(input, field);
		if (!descriptor || !('value' in descriptor)) {
			throw new Error('Session writes require data fields');
		}
		result[field] = descriptor.value;
	}
	return result;
}

/** Session-local intent only. Association IDs are review identity, not credentials. */
export class BundledSessionSource implements EnablementSource<BundledPlanningSnapshot> {
	#snapshot: BundledPlanningSnapshot;
	#available = true;
	#listener: ((event: LiveSourceEvent) => void) | null = null;

	constructor(catalog: PlanningCatalog) {
		if (!isBundledPlanningCatalog(catalog)) {
			throw new Error('Unknown bundled catalog provenance');
		}
		this.#snapshot = captureBundledPlanningSnapshot({
			complete: true,
			source: { association: crypto.randomUUID(), revision: 0 },
			catalog,
			provenance: { kind: 'bundled', catalog },
			projects: [],
			windows: [],
			instances: [],
			overrides: [],
			// Seed explicit choices only for this trusted, session-local bundled catalog.
			applications: catalog.components.map(({ packageId, componentId, defaultEnabled }) => ({
				packageId,
				componentId,
				choice: defaultEnabled ? 'enabled' : 'disabled',
			})),
			prerequisites: catalog.components.map(({ packageId, componentId }) => ({
				packageId,
				componentId,
				projectId: null,
				blockers: [],
			})),
			retryPolicy: 'automatic',
		});
	}

	get available(): boolean {
		return this.#available;
	}

	read(): BundledPlanningSnapshot {
		return this.#snapshot;
	}

	subscribe(listener: (event: LiveSourceEvent) => void): () => void {
		if (!this.#available || this.#listener || typeof listener !== 'function') {
			throw new Error('Session source subscriber unavailable');
		}
		const delivery = (event: LiveSourceEvent) => listener(event);
		this.#listener = delivery;
		return () => {
			if (this.#listener === delivery) {
				this.#listener = null;
			}
		};
	}

	#notify(event: LiveSourceEvent): void {
		try {
			this.#listener?.(Object.freeze(event));
		} catch {
			// Observer failure cannot roll back an already committed choice batch.
		}
	}

	close(): void {
		if (!this.#available) {
			return;
		}
		this.#available = false;
		this.#notify({ owner: null, replaced: true });
		this.#listener = null;
	}

	admit(
		expected: BundledPlanningSnapshot['source'],
		owner: object,
		changes: readonly EnablementChoiceChange[] = [],
		policy?: BundledPlanningSnapshot['retryPolicy'],
	): LiveWriteAdmission {
		if (!this.#available || policy !== undefined || owner === null || typeof owner !== 'object') {
			return { accepted: false };
		}
		const current = this.#snapshot;
		let applications: BundledPlanningSnapshot['applications'];
		try {
			const stamp = dataRecord(expected, ['association', 'revision']);
			if (
				stamp.association !== current.source.association ||
				stamp.revision !== current.source.revision
			) {
				return { accepted: false };
			}
			if (
				!Array.isArray(changes) ||
				changes.length > current.catalog.components.length ||
				Reflect.ownKeys(changes).length !== changes.length + 1
			) {
				return { accepted: false };
			}
			const edits = new Map<string, 'enabled' | 'disabled'>();
			for (let index = 0; index < changes.length; index++) {
				const descriptor = Object.getOwnPropertyDescriptor(changes, String(index));
				const change = dataRecord(descriptor && 'value' in descriptor ? descriptor.value : null, [
					'component',
					'projectId',
					'before',
					'after',
					'reason',
				]);
				const component = dataRecord(change.component, ['packageId', 'componentId']);
				const row = current.applications.find(
					(row) =>
						row.packageId === component.packageId && row.componentId === component.componentId,
				);
				if (
					!row ||
					edits.has(row.packageId) ||
					change.projectId !== null ||
					(change.before !== 'enabled' && change.before !== 'disabled') ||
					row.choice !== change.before ||
					(change.after !== 'enabled' && change.after !== 'disabled') ||
					(change.reason !== 'requested' && change.reason !== 'required-provider')
				) {
					return { accepted: false };
				}
				edits.set(row.packageId, change.after);
			}
			applications = current.applications.map((row) => ({
				...row,
				choice: edits.get(row.packageId) ?? row.choice,
			}));
		} catch {
			return { accepted: false };
		}
		if (changes.length !== 0) {
			if (current.source.revision === Number.MAX_SAFE_INTEGER) {
				this.close();
				return { accepted: false };
			}
			const snapshot = captureBundledPlanningSnapshot({
				...current,
				source: { ...current.source, revision: current.source.revision + 1 },
				applications,
			});
			this.#snapshot = snapshot;
			this.#notify({ owner, replaced: false });
		}
		return {
			accepted: true,
			completion: Promise.resolve(Object.freeze({ status: 'saved-to-memory' })),
		};
	}
}
