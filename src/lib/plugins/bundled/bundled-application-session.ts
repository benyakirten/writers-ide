import type { SveltePresentation } from '@writers-ide/plugins/svelte';
import { createApplicationComponentHost } from '../host/application-component-host.svelte';
import { createBundledCatalog, type TrialCommitHistoryRegistration } from './bundled-catalog';
import { InsertElementsSlot } from '../../editor/local-project/insert-elements/insert-elements.svelte';
import { ProjectFileUpdateSlot } from '../../editor/local-project/file-updates/project-file-updates';
import { ProjectRevisionHistorySlot } from '../../editor/local-project/revision-history/project-revision-history.svelte';
import { ProjectOutlineSlot } from '../../editor/local-project/outline/project-outline.svelte';
import { BundledSessionSource } from './bundled-session-source';
import {
	EnablementCoreCoordinator,
	type EnablementCoreOptions,
} from '../enablement/core/enablement-core';
import type {
	EnablementClosePreparation,
	EnablementPreview,
	EnablementRequest,
} from '../enablement/core/enablement-core';
import type { BundledManagementSnapshot, BundledPluginManagement } from './bundled-management';

function message(error: unknown): string {
	return error instanceof Error ? error.message : String(error);
}

type Assembly = ReturnType<typeof createApplicationComponentHost>;
type SessionOptions = {
	trialCommitHistory?: TrialCommitHistoryRegistration;
	gitUndoTrial?: boolean;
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
	readonly #cleanups = new Set<Promise<void>>();
	readonly #preparations = new WeakMap<EnablementClosePreparation, EnablementClosePreparation>();
	#cleanupFailed = false;
	#cleanupFailure: unknown;
	#shutdownError: string | null = null;
	#managementSubscription: { notify: () => void; release: () => void } | null = null;
	readonly management: BundledPluginManagement;
	readonly outlineSlot = new ProjectOutlineSlot();
	readonly elementsSlot = new InsertElementsSlot();
	readonly fileUpdateSlot: ProjectFileUpdateSlot | undefined;
	readonly revisionHistorySlot: ProjectRevisionHistorySlot | undefined;

	constructor(options: SessionOptions = {}) {
		this.fileUpdateSlot = options.gitUndoTrial ? new ProjectFileUpdateSlot() : undefined;
		this.revisionHistorySlot = options.gitUndoTrial ? new ProjectRevisionHistorySlot() : undefined;
		const { catalog, entries } = createBundledCatalog(
			(cleanup) => this.#ownCleanup(cleanup),
			this.outlineSlot,
			options.gitUndoTrial ? null : this.elementsSlot,
			options.trialCommitHistory,
			this.fileUpdateSlot,
			this.revisionHistorySlot,
		);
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
				this.#subscribe(listener),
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
		if (this.#startupError || this.#cleanupFailed || this.#shutdownError !== null) {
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
		if (this.#shutdownError !== null) {
			adapterErrors.push({ placementId: 'workspace', message: this.#shutdownError });
		} else if (this.#cleanupFailed) {
			adapterErrors.push({ placementId: 'workspace', message: message(this.#cleanupFailure) });
		}
		return Object.freeze({
			...snapshot,
			unavailable:
				snapshot.unavailable ||
				this.#startupError !== null ||
				this.#cleanupFailed ||
				this.#shutdownError !== null,
			adapterErrors: Object.freeze(adapterErrors.map((error) => Object.freeze(error))),
		});
	}

	prepareClose(): EnablementClosePreparation {
		this.#assertAvailable();
		const preparation = this.#coordinator.prepareClose();
		const retained = this.#preparations.get(preparation);
		if (retained) {
			return retained;
		}
		const guarded = Object.freeze({
			settled: preparation.settled,
			observeForResume: () => {
				this.#assertAvailable();
				return preparation.observeForResume();
			},
			resume: (expectedGeneration?: number) => {
				this.#assertAvailable();
				preparation.resume(expectedGeneration);
			},
		});
		this.#preparations.set(preparation, guarded);
		return guarded;
	}

	#subscribe(listener: (snapshot: BundledManagementSnapshot) => void): () => void {
		let stop = () => {};
		const release = () => {
			stop();
			if (this.#managementSubscription?.notify === notify) {
				this.#managementSubscription = null;
			}
		};
		const notify = () => {
			try {
				listener(this.#snapshot());
			} catch (error) {
				release();
				throw error;
			}
		};
		stop = this.#coordinator.subscribe(notify);
		if (!this.#shutdown) {
			this.#managementSubscription = { notify, release };
		}
		return release;
	}

	#ownCleanup(cleanup: Promise<void>): void {
		// Observe rejection immediately, including provider retirement before session shutdown.
		const settled = cleanup.catch((error: unknown) => {
			if (!this.#cleanupFailed) {
				this.#cleanupFailed = true;
				this.#cleanupFailure = error;
				try {
					this.#managementSubscription?.notify();
				} catch {
					// A throwing listener has released its subscription; cleanup stays owned.
				}
			}
		});
		this.#cleanups.add(settled);
		void settled.then(() => this.#cleanups.delete(settled));
	}

	async #finishShutdown(hostShutdown: Promise<void>): Promise<void> {
		let hostFailed = false;
		let hostFailure: unknown;
		try {
			await hostShutdown;
		} catch (error) {
			hostFailed = true;
			hostFailure = error;
		}
		// Host callbacks retire services synchronously. Keep earlier retirements owned as well.
		while (this.#cleanups.size > 0) {
			await Promise.all(this.#cleanups);
		}
		if (hostFailed && this.#cleanupFailed) {
			throw new AggregateError(
				[hostFailure, this.#cleanupFailure],
				'Bundled session cleanup failed',
			);
		}
		if (hostFailed) {
			throw hostFailure;
		}
		if (this.#cleanupFailed) {
			throw this.#cleanupFailure;
		}
	}

	shutdown(): Promise<void> {
		if (!this.#shutdown) {
			this.#managementSubscription?.release();
			const hostShutdown = this.#coordinator.shutdown();
			this.#shutdown = this.#finishShutdown(hostShutdown)
				.catch((error: unknown) => {
					this.#shutdownError = message(error);
					throw error;
				})
				.finally(() => this.#source.close());
		}
		return this.#shutdown;
	}
}

export type BundledSessionLease = {
	readonly session: BundledApplicationSession;
	release(): Promise<void>;
};

/** The lease remains held after failed cleanup. A replacement must not overlap it. */
export function createBundledSessionOwner(
	create = (options?: SessionOptions) => new BundledApplicationSession(options),
) {
	let current: { lease: BundledSessionLease; closing: Promise<void> | null } | null = null;
	return async function acquire(options?: SessionOptions): Promise<BundledSessionLease> {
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
		const session = create(options);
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
