import type { SveltePresentation } from '@writers-ide/plugins/svelte';
import { createApplicationComponentHost } from './application-component-host.svelte';
import { createBundledCatalog } from './bundled-catalog';
import { BundledSessionSource } from './bundled-session-source';
import { EnablementCoreCoordinator, type EnablementCoreOptions } from './enablement-core';
import type {
	EnablementClosePreparation,
	EnablementPreview,
	EnablementRequest,
} from './enablement-core';
import type { BundledManagementSnapshot, BundledPluginManagement } from './bundled-management';

function message(error: unknown): string {
	return error instanceof Error ? error.message : String(error);
}

type Assembly = ReturnType<typeof createApplicationComponentHost>;
type SessionOptions = {
	createAssembly?: (
		options: Parameters<EnablementCoreOptions<SveltePresentation>['createAssembly']>[0],
	) => Assembly;
};

/** One workspace lifetime. The manager receives only the reviewed facade below. */
export class BundledApplicationSession {
	readonly #source: BundledSessionSource;
	readonly #coordinator: EnablementCoreCoordinator<SveltePresentation>;
	#assembly: Assembly | null = null;
	#startupError: string | null = null;
	#shutdown: Promise<void> | null = null;
	readonly management: BundledPluginManagement;

	constructor(options: SessionOptions = {}) {
		const { catalog, entries } = createBundledCatalog();
		this.#source = new BundledSessionSource(catalog);
		this.#coordinator = new EnablementCoreCoordinator({
			source: this.#source,
			entries,
			createAssembly: (hostOptions) => {
				const assembly = options.createAssembly
					? options.createAssembly(hostOptions)
					: createApplicationComponentHost(hostOptions);
				this.#assembly = assembly;
				return assembly;
			},
		});
		this.management = Object.freeze({
			snapshot: () => this.#snapshot(),
			subscribe: (listener: (snapshot: BundledManagementSnapshot) => void) =>
				this.#coordinator.subscribe(() => listener(this.#snapshot())),
			review: (request: EnablementRequest) => {
				this.#assertAvailable();
				return this.#coordinator.review(request);
			},
			confirm: (preview: EnablementPreview, consent: { consent: boolean }) => {
				this.#assertAvailable();
				return this.#coordinator.confirm(preview, consent);
			},
			cancelReview: () => this.#coordinator.cancelReview(),
		});
		try {
			this.#coordinator.openWindow('workspace', 'Workspace');
		} catch (error) {
			// The coordinator retains failed initialization/cleanup ownership until shutdown.
			this.#startupError = message(error);
		}
	}

	#assertAvailable(): void {
		if (this.#startupError) {
			throw new Error('Plugin session unavailable');
		}
	}

	#snapshot(): BundledManagementSnapshot {
		const snapshot = this.#coordinator.snapshot();
		const adapterErrors =
			this.#assembly?.errors.map(({ placementId, error }) => ({
				placementId,
				message: message(error),
			})) ?? [];
		if (this.#startupError) {
			adapterErrors.push({ placementId: 'workspace', message: this.#startupError });
		}
		return Object.freeze({
			...snapshot,
			unavailable: snapshot.unavailable || this.#startupError !== null,
			adapterErrors: Object.freeze(adapterErrors.map((error) => Object.freeze(error))),
		});
	}

	prepareClose(): EnablementClosePreparation {
		this.#assertAvailable();
		return this.#coordinator.prepareClose();
	}

	shutdown(): Promise<void> {
		if (!this.#shutdown) {
			this.#shutdown = this.#coordinator.shutdown().finally(() => this.#source.close());
		}
		return this.#shutdown;
	}
}

export type BundledSessionLease = {
	readonly session: BundledApplicationSession;
	release(): Promise<void>;
};

/** The lease remains held after failed cleanup. A replacement must not overlap it. */
export function createBundledSessionOwner(create = () => new BundledApplicationSession()) {
	let current: { lease: BundledSessionLease; closing: Promise<void> | null } | null = null;
	return async function acquire(): Promise<BundledSessionLease> {
		if (current) {
			if (!current.closing) {
				throw new Error('The workspace already owns a plugin session');
			}
			await current.closing;
		}
		// Another acquisition may have resumed from the same completed teardown.
		if (current) {
			throw new Error('The workspace already owns a plugin session');
		}
		const session = create();
		const record = {
			lease: Object.freeze({ session, release }),
			closing: null as Promise<void> | null,
		};
		function release(): Promise<void> {
			if (!record.closing) {
				record.closing = session.shutdown().then(() => {
					if (current === record) {
						current = null;
					}
				});
			}
			return record.closing;
		}
		current = record;
		return record.lease;
	};
}

export const acquireBundledApplicationSession = createBundledSessionOwner();

// Feature implementations and the catalog cannot be hot-swapped into an existing session.
if (import.meta.hot) {
	import.meta.hot.accept(() => window.location.reload());
}
