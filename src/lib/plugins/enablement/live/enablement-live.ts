import type { ProjectReference } from '@writers-ide/plugins';
import type { SetupObservation } from '../../../../../packages-js/plugins/host/command-component-host';
import type { CommandDiagnostic } from '../../../../../packages-js/plugins/dispatch/command-dispatcher';
import type {
	ManifestAssemblyBridge,
	TrustedManifestEntry,
} from '../../manifest/manifest-component-assembly';
import { EnablementPlanner } from '../planner/planner';
import { captureEnablementSnapshot } from '../planner/snapshot';
import {
	componentKey,
	contextKey,
	instanceKey,
	freezePlanningData,
	type EnablementSnapshot,
	type PlanningSnapshot,
	type EnablementRequest,
	type EnablementPreview,
	type EnablementInstanceTarget,
} from '../planner/model';
import type {
	EnablementSource,
	LiveWriteResult,
	LiveSourceEvent,
} from '../enablement-source-contract';
import { EnablementLiveWindow, type LiveRow } from './enablement-live-window';

export type EnablementLiveOptions<
	Presentation,
	Snapshot extends PlanningSnapshot = EnablementSnapshot,
> = {
	readonly source: EnablementSource<Snapshot>;
	readonly capture?: (input: unknown) => Snapshot;
	readonly retryRequiredFailures?: boolean;
	readonly limits?: {
		readonly windows: number;
		readonly slotsPerWindow: number;
		readonly openingsPerWindow: number;
	};
	readonly entries: readonly TrustedManifestEntry<Presentation>[];
	readonly createAssembly: (options: {
		readonly windowId: string;
		readonly recordSetup: (observation: SetupObservation) => void;
		readonly diagnostics: (diagnostic: CommandDiagnostic) => void;
	}) => ManifestAssemblyBridge<Presentation>;
};
export type EnablementLiveResult = {
	readonly write: LiveWriteResult['status'] | 'not-needed' | 'refused';
	readonly instances: readonly (EnablementInstanceTarget & {
		readonly outcome:
			| 'unchanged'
			| 'started'
			| 'stopped'
			| 'blocked'
			| 'setup-failed'
			| 'departed'
			| 'unfinished';
	})[];
};
export type EnablementLiveSnapshot<Snapshot extends PlanningSnapshot = EnablementSnapshot> = {
	readonly planning: Snapshot;
	readonly planningCurrent: boolean;
	readonly pending: boolean;
	readonly unavailable: boolean;
	readonly closed: boolean;
	readonly result: EnablementLiveResult | null;
};
// Application-owned preparation only. Native consent and editor fencing are separate.
export interface EnablementClosePreparation {
	readonly settled: Promise<void>;
	observeForResume(): number;
	resume(expectedGeneration?: number): void;
}

type Review<Snapshot extends PlanningSnapshot> = {
	planner: EnablementPlanner<Snapshot>;
	owners: readonly { id: string; generation: number }[];
	preview: EnablementPreview;
	generation: number;
	stamp: EnablementSnapshot['source'];
};

function captureTrustedEntry<Presentation>(
	entry: TrustedManifestEntry<Presentation>,
): TrustedManifestEntry<Presentation> {
	const implementation = entry.implementation;
	const activate = implementation.activate;
	return Object.freeze({
		packageId: entry.packageId,
		componentId: entry.componentId,
		entry: entry.entry,
		implementation: Object.freeze({
			activate: (context: Parameters<typeof activate>[0]) => activate.call(implementation, context),
		}),
	});
}

/** Shared trusted-owner execution. Sources own choices, never native authority. */
export class EnablementLiveCoordinator<
	Presentation = unknown,
	Snapshot extends PlanningSnapshot = EnablementSnapshot,
> {
	readonly #options: EnablementLiveOptions<Presentation, Snapshot>;
	readonly #windows = new Map<string, EnablementLiveWindow<Presentation>>();
	readonly #closingWindows = new Set<string>();
	readonly #release: () => void;
	readonly #captureInput: (input: unknown) => Snapshot;
	readonly #catalogIdentity: object | null;
	readonly #limits: {
		readonly windows: number;
		readonly slotsPerWindow: number;
		readonly openingsPerWindow: number;
	};
	#confirmed: Snapshot;
	#lastPlanning: Snapshot;
	#captureFault: 'planning-capture-failed' | null = null;
	#generation = 0;
	#review: Review<Snapshot> | null = null;
	#pending: Promise<EnablementLiveResult> | null = null;
	#action: object | null = null;
	#external = false;
	#operation = false;
	#dirty = false;
	#scheduled = false;
	#delivery = false;
	#unavailable = false;
	#closed = false;
	#result: EnablementLiveResult | null = null;
	#listener: ((snapshot: EnablementLiveSnapshot<Snapshot>) => void) | null = null;
	#shutdown: Promise<void> | null = null;
	#closePreparation: EnablementClosePreparation | null = null;
	#deferred = new Map<string, () => void>();
	constructor(options: EnablementLiveOptions<Presentation, Snapshot>) {
		this.#captureInput =
			options.capture ??
			((input) => {
				if (options.source.caseId === undefined) {
					throw new Error('Fixture case identity required');
				}
				return captureEnablementSnapshot(input, options.source.caseId) as Snapshot;
			});
		this.#limits = Object.freeze({
			windows: 2,
			slotsPerWindow: 16,
			openingsPerWindow: 2,
			...options.limits,
		});
		for (const [key, maximum] of [
			['windows', 2],
			['slotsPerWindow', 16],
			['openingsPerWindow', 2],
		] as const) {
			const value = this.#limits[key];
			if (
				!Number.isSafeInteger(value) ||
				value < (key === 'openingsPerWindow' ? 0 : 1) ||
				value > maximum
			) {
				throw new Error('Invalid live bounds');
			}
		}
		this.#options = {
			...options,
			entries: options.entries.map(captureTrustedEntry),
		};
		const keys = this.#options.entries.map(componentKey);
		if (keys.length > 8 || new Set(keys).size !== keys.length) {
			throw new Error('Invalid trusted entries');
		}
		this.#confirmed = this.#captureInput(options.source.read());
		this.#catalogIdentity =
			'provenance' in this.#confirmed ? this.#confirmed.provenance.catalog : null;
		if (this.#confirmed.windows.length || this.#confirmed.instances.length) {
			throw new Error('Source must not own live windows');
		}
		this.#lastPlanning = this.#capture();
		this.#release = options.source.subscribe((event) => this.#sourceChanged(event));
	}
	#advance(): void {
		if (!Number.isSafeInteger(this.#generation + 1)) {
			this.#unavailable = true;
			return;
		}
		this.#generation++;
		this.#notify();
	}
	#assertAvailable(): void {
		if (this.#closed || this.#unavailable || !this.#options.source.available) {
			throw new Error('Unavailable');
		}
		for (const owner of this.#windows.values()) {
			if (!owner.ready || !owner.bridge.host.setupObservationHealthy) {
				throw new Error('Unavailable owner');
			}
		}
	}
	#assertIdle(): void {
		this.#assertAvailable();
		if (this.#action || this.#operation || this.#closePreparation) {
			throw new Error('Busy');
		}
	}
	prepareClose(): EnablementClosePreparation {
		if (this.#closed) {
			throw new Error('Unavailable');
		}
		if (this.#closePreparation) {
			return this.#closePreparation;
		}
		// Settlement starts in a microtask, after the handle and any reentrant action are retained.
		const preparation: EnablementClosePreparation = Object.freeze({
			settled: Promise.resolve().then(() => this.#settleClose(preparation)),
			observeForResume: () => {
				this.#refreshClosePreparation(preparation);
				return this.#generation;
			},
			resume: (expectedGeneration?: number) => this.#resumeClose(preparation, expectedGeneration),
		});
		this.#closePreparation = preparation;
		this.#review = null;
		this.#notify();
		return preparation;
	}
	#checkClosePreparation(preparation: EnablementClosePreparation): void {
		if (this.#closePreparation !== preparation) {
			throw new Error('Stale close preparation');
		}
		this.#assertAvailable();
		if (this.#operation) {
			throw new Error('Busy');
		}
	}
	#refreshClosePreparation(preparation: EnablementClosePreparation): void {
		this.#checkClosePreparation(preparation);
		const current = this.#validatedCapture();
		if (current === null) {
			throw new Error('Planning capture unavailable');
		}
		if (!this.#action) {
			this.#confirmed = current;
		}
		this.#latch();
		this.#safety();
		const planning = this.#validatedCapture();
		if (planning === null) {
			throw new Error('Planning capture unavailable');
		}
		this.#checkClosePreparation(preparation);
	}
	async #settleClose(preparation: EnablementClosePreparation): Promise<void> {
		await this.#pending;
		this.#refreshClosePreparation(preparation);
	}
	#resumeClose(preparation: EnablementClosePreparation, expectedGeneration?: number): void {
		this.#refreshClosePreparation(preparation);
		if (expectedGeneration !== undefined && expectedGeneration !== this.#generation) {
			throw new Error('Close preparation observation changed');
		}
		this.#closePreparation = null;
		this.#dirty = true;
		this.#notify();
		this.#schedule();
	}
	#capture(safety = false): Snapshot {
		const source = this.#options.source.read();
		if (
			this.#catalogIdentity !== null &&
			(!('provenance' in source) || source.provenance.catalog !== this.#catalogIdentity)
		) {
			throw new Error('Bundled catalog replaced');
		}
		const intent = safety ? this.#confirmed : source;
		const windows = [...this.#windows.values()].map((owner) => ({
			id: owner.id,
			name: owner.name,
			openings: [...owner.openings.values()].map((reference) => ({
				id: reference.openingId,
				projectId: reference.id,
			})),
		}));
		const instances = [...this.#windows.values()].flatMap((owner) => owner.instances());
		const prerequisites = source.prerequisites.map((row) => {
			const entry = this.#options.entries.find(
				(entry) => componentKey(entry) === componentKey(row),
			);
			const component = source.catalog.components.find(
				(component) => componentKey(component) === componentKey(row),
			)!;
			return !entry || entry.entry !== component.entry
				? { ...row, blockers: [...new Set([...row.blockers, 'entry-unavailable' as const])] }
				: row;
		});
		return this.#captureInput({
			...source,
			applications: intent.applications,
			overrides: intent.overrides,
			retryPolicy: intent.retryPolicy,
			source: { association: source.source.association, revision: this.#generation },
			prerequisites,
			windows,
			instances,
		});
	}
	#validatedCapture(safety = false): Snapshot | null {
		try {
			const planning = this.#capture(safety);
			if (!safety) {
				this.#lastPlanning = planning;
			}
			return planning;
		} catch {
			if (this.#captureFault === null) {
				this.#captureFault = 'planning-capture-failed';
				this.#unavailable = true;
				this.#review = null;
				this.#advance();
			}
			return null;
		}
	}
	#planner(safety = false): EnablementPlanner<Snapshot> {
		const planning = this.#validatedCapture(safety);
		if (planning === null) {
			throw new Error('Planning capture unavailable');
		}
		return new EnablementPlanner(planning, this.#captureInput, this.#options.retryRequiredFailures);
	}
	#sourceChanged(event: LiveSourceEvent): void {
		this.#advance();
		if (event.replaced) {
			this.#unavailable = true;
			this.#review = null;
		}
		if (event.owner !== this.#action || event.owner === null) {
			this.#external = true;
			this.#dirty = true;
			if (!this.#action) {
				this.#confirmed = this.#options.source.read();
			}
			this.#latch();
			this.#schedule();
		}
	}
	#changed(external: boolean): void {
		this.#advance();
		if (external || !this.#operation) {
			this.#external = true;
			this.#dirty = true;
			this.#schedule();
		}
		// Publication loss is external even when an author triggers it during setup.
		this.#latch();
	}
	#latch(): void {
		if (!this.#confirmed || !this.#windows.size || this.#captureFault !== null) {
			return;
		}
		const recorderUnavailable = [...this.#windows.values()].some(
			(owner) => !owner.bridge.host.setupObservationHealthy,
		);
		if (recorderUnavailable) {
			return;
		}
		const planning = this.#validatedCapture(true);
		if (planning === null) {
			return;
		}
		const planner = new EnablementPlanner(
			planning,
			this.#captureInput,
			this.#options.retryRequiredFailures,
		);
		const preview = planner.preview({ kind: 'recheck' });
		for (const instance of preview.instances) {
			const physical = instance.blockers.some(
				(blocker) =>
					!['manual-retry', 'activation-failed', 'disabled', 'unconfigured'].includes(blocker.code),
			);
			if (!physical) {
				continue;
			}
			const found = this.#find(instance);
			if (!found) {
				continue;
			}
			const context = preview.contexts.find((value) => contextKey(value) === contextKey(instance));
			if (context?.effective !== 'enabled') {
				continue;
			}
			if (!found.row.blocked) {
				found.row.blocked = true;
				this.#advance();
			}
			if (instance.observed.activationId && !found.row.stopActivation) {
				found.row.stopActivation = instance.observed.activationId;
				this.#external = true;
				this.#dirty = true;
			}
		}
	}
	#schedule(): void {
		if (this.#scheduled || this.#closed) {
			return;
		}
		this.#scheduled = true;
		queueMicrotask(() => {
			this.#scheduled = false;
			if (this.#closed || this.#operation) {
				return;
			}
			this.#safety();
			if (!this.#closePreparation && !this.#action && this.#dirty && !this.#unavailable) {
				this.#dirty = false;
				this.#runAutomatic();
			}
		});
	}
	#find(
		target: EnablementInstanceTarget,
	): { owner: EnablementLiveWindow<Presentation>; row: LiveRow } | null {
		const owner = this.#windows.get(target.windowId);
		const row = owner?.rows.find(
			(row) =>
				componentKey(row.component) === componentKey(target) &&
				(row.project?.openingId ?? null) === target.openingId,
		);
		return owner && row ? { owner, row } : null;
	}
	#hostOperation<T>(callback: () => T): T {
		if (this.#operation) {
			throw new Error('Busy');
		}
		this.#operation = true;
		try {
			return callback();
		} finally {
			this.#operation = false;
			const deferred = [...this.#deferred.values()];
			this.#deferred.clear();
			for (const close of deferred) {
				close();
			}
			if (this.#dirty) {
				this.#schedule();
			}
		}
	}
	#safety(): void {
		if (this.#operation) {
			return;
		}
		for (const owner of this.#windows.values()) {
			for (const row of owner.rows) {
				if (!row.stopActivation) {
					continue;
				}
				const runtime = owner.bridge.host.get(row.slotId);
				const activation = row.stopActivation;
				row.stopActivation = null;
				if (runtime?.instanceId === activation) {
					try {
						this.#hostOperation(() => owner.bridge.host.deactivate(row.slotId, { cascade: true }));
					} catch {
						this.#unavailable = true;
					}
				}
			}
		}
	}
	review(request: EnablementRequest): EnablementPreview {
		this.#assertIdle();
		const planner = this.#planner();
		const preview = planner.preview(request);
		const owners = [...this.#windows.values()].map(({ id, generation }) => ({ id, generation }));
		this.#review = {
			planner,
			owners,
			preview,
			generation: this.#generation,
			stamp: this.#options.source.read().source,
		};
		return preview;
	}
	confirm(
		preview: EnablementPreview,
		options: { consent: boolean },
	): Promise<EnablementLiveResult> {
		this.#assertIdle();
		const review = this.#review;
		if (!review || review.preview !== preview) {
			throw new Error('Foreign or retired review');
		}
		const stamp = this.#options.source.read().source;
		if (
			review.generation !== this.#generation ||
			review.stamp.association !== stamp.association ||
			review.stamp.revision !== stamp.revision
		) {
			throw new Error('Review required');
		}
		const ownerChanged = review.owners.some(
			({ id, generation }) => this.#windows.get(id)?.generation !== generation,
		);
		const currentPlanner = this.#planner();
		const comparison = review.planner.compare(preview, currentPlanner);
		if (ownerChanged || comparison.status !== 'unchanged') {
			throw new Error('Review required');
		}
		if (preview.requiresConsent && options.consent !== true) {
			throw new Error('Consent required');
		}
		this.#review = null;
		return this.#admit(preview, review.stamp);
	}
	cancelReview(preview?: EnablementPreview): void {
		if (preview === undefined || this.#review?.preview === preview) {
			this.#review = null;
		}
	}
	status(): EnablementLiveSnapshot<Snapshot> {
		return this.snapshot();
	}
	setPolicy(policy: EnablementSnapshot['retryPolicy']): Promise<EnablementLiveResult> {
		this.#assertIdle();
		if ('provenance' in this.#confirmed) {
			throw new Error('Bundled retry policy is fixed');
		}
		if (policy !== 'automatic' && policy !== 'manual') {
			throw new Error('Invalid policy');
		}
		this.#review = null;
		const preview = this.#planner().preview({ kind: 'recheck' });
		return this.#admit(preview, this.#options.source.read().source, policy);
	}
	#admit(
		preview: EnablementPreview,
		stamp: EnablementSnapshot['source'],
		policy?: EnablementSnapshot['retryPolicy'],
	): Promise<EnablementLiveResult> {
		this.#action = {};
		this.#external = false;
		const owner = this.#action;
		const hasWrite =
			policy !== undefined ||
			preview.changes.length > 0 ||
			(preview.request.kind !== 'retry' &&
				!('provenance' in this.#confirmed) &&
				(preview.request.kind === 'application-choice' ||
					preview.request.kind === 'project-choice'));
		const execute = async (): Promise<EnablementLiveResult> => {
			let write: EnablementLiveResult['write'] = 'not-needed';
			if (hasWrite) {
				const admission = this.#options.source.admit(stamp, owner, preview.changes, policy);
				if (!admission.accepted) {
					write = 'refused';
				} else {
					write = (await admission.completion).status;
				}
			}
			if (write === 'unknown') {
				this.#unavailable = true;
			}
			this.#confirmed = this.#options.source.read();
			this.#safety();
			const apply = write === 'not-needed' || write === 'saved-to-memory';
			const instances = apply
				? this.#reconcile(preview, policy !== undefined)
				: this.#observeUnapplied(preview);
			if (policy !== undefined && write === 'saved-to-memory') {
				this.#dirty = true;
			}
			const recoveredProvider = instances.some((instance) => instance.outcome === 'started');
			const blockedDependents = [...this.#windows.values()].some((window) =>
				window.rows.some((row) => row.blocked && row.setup !== 'failed'),
			);
			if (recoveredProvider && blockedDependents && this.#confirmed.retryPolicy === 'automatic') {
				this.#dirty = true;
			}
			const result = freezePlanningData({ write, instances });
			this.#result = result;
			return result;
		};
		// The action token is installed before synchronous source admission/notification.
		this.#pending = execute().finally(() => {
			this.#action = null;
			this.#pending = null;
			this.#notify();
			if (this.#dirty) {
				this.#schedule();
			}
		});
		this.#notify();
		return this.#pending;
	}
	#observeUnapplied(envelope: EnablementPreview): EnablementLiveResult['instances'] {
		const observe = (
			target: EnablementPreview['instances'][number],
		): EnablementLiveResult['instances'][number] => {
			const { packageId, componentId, projectId, windowId, openingId } = target;
			const found = this.#find(target);
			const runtime = found?.owner.bridge.host.get(found.row.slotId);
			const stopped = target.observed.status === 'active' && runtime?.status !== 'active';
			const outcome = !found ? 'departed' : stopped ? 'stopped' : 'unchanged';
			return { packageId, componentId, projectId, windowId, openingId, outcome };
		};
		return envelope.instances.map(observe);
	}
	#reconcile(envelope: EnablementPreview, policyOnly = false): EnablementLiveResult['instances'] {
		const outcomes = new Map<string, EnablementLiveResult['instances'][number]>();
		const record = (
			target: EnablementInstanceTarget,
			outcome: EnablementLiveResult['instances'][number]['outcome'],
		) => {
			const { packageId, componentId, projectId, windowId, openingId } = target;
			outcomes.set(instanceKey(target), {
				packageId,
				componentId,
				projectId,
				windowId,
				openingId,
				outcome,
			});
		};
		for (const target of envelope.instances) {
			const found = this.#find(target);
			if (!found) {
				record(target, 'departed');
				continue;
			}
			const runtime = found.owner.bridge.host.get(found.row.slotId);
			const stopped = target.observed.status === 'active' && runtime?.status !== 'active';
			const blocked = runtime?.status !== 'active' && target.blockers.length > 0;
			record(target, stopped ? 'stopped' : blocked ? 'blocked' : 'unchanged');
		}
		for (const target of envelope.stops) {
			const found = this.#find(target);
			if (!found || this.#closed) {
				continue;
			}
			if (!found.owner.ready || this.#unavailable) {
				record(target, 'unfinished');
				continue;
			}
			const current = this.#planner().preview({ kind: 'recheck' });
			if (!current.stops.some((value) => instanceKey(value) === instanceKey(target))) {
				continue;
			}
			try {
				this.#hostOperation(() =>
					found.owner.bridge.host.deactivate(found.row.slotId, { cascade: true }),
				);
				record(target, 'stopped');
			} catch {
				record(target, 'unfinished');
				this.#unavailable = true;
			}
		}
		const attempted = new Set<string>();
		for (const target of policyOnly ? [] : envelope.starts) {
			if (this.#closed || this.#unavailable || this.#external) {
				record(target, 'unfinished');
				continue;
			}
			const found = this.#find(target);
			if (!found) {
				record(target, 'departed');
				continue;
			}
			if (!found.owner.ready) {
				record(target, 'unfinished');
				continue;
			}
			const request: EnablementRequest =
				envelope.request.kind === 'retry' ? envelope.request : { kind: 'recheck' };
			const fresh = this.#planner().preview(request);
			const eligible = fresh.starts.some((value) => instanceKey(value) === instanceKey(target));
			const key = instanceKey(target);
			if (!eligible || !found.row.registered || attempted.has(key)) {
				record(target, 'blocked');
				continue;
			}
			// Never let activate(consumer) implicitly attempt a missing/failed provider.
			const context = fresh.contexts.find((value) => contextKey(value) === contextKey(target))!;
			const providersReady = context.required.every((provider) =>
				fresh.instances.some(
					(value) =>
						contextKey(value) === contextKey(provider) &&
						value.windowId === target.windowId &&
						(provider.projectId === null || value.openingId === target.openingId) &&
						value.observed.status === 'active',
				),
			);
			if (
				!providersReady ||
				found.owner.bridge.host.unavailableRequiredPublications(found.row.slotId).length
			) {
				found.row.blocked = true;
				record(target, 'blocked');
				continue;
			}
			attempted.add(key);
			try {
				this.#hostOperation(() => found.owner.bridge.host.activate(found.row.slotId));
				record(target, 'started');
			} catch {
				record(target, found.row.setup === 'failed' ? 'setup-failed' : 'blocked');
			}
			if (!found.owner.bridge.host.setupObservationHealthy) {
				this.#unavailable = true;
				record(target, 'unfinished');
			}
			this.#latch();
			this.#safety();
		}
		const finalOutcomes = [...outcomes.values()];
		return finalOutcomes.map((outcome) => {
			const found = this.#find(outcome);
			if (!found) {
				return { ...outcome, outcome: 'departed' as const };
			}
			const runtime = found.owner.bridge.host.get(found.row.slotId);
			if (outcome.outcome === 'started' && runtime?.status !== 'active') {
				return { ...outcome, outcome: 'stopped' as const };
			}
			return outcome;
		});
	}
	#runAutomatic(): void {
		if (this.#closePreparation) {
			this.#dirty = true;
			return;
		}
		const incomplete = [...this.#windows.values()].some((owner) => !owner.ready);
		if (incomplete) {
			this.#dirty = true;
			return;
		}
		try {
			this.#assertIdle();
			this.#action = {};
			this.#external = false;
			const preview = this.#planner().preview({ kind: 'recheck' });
			this.#reconcile(preview);
		} catch {
			this.#unavailable = true;
		} finally {
			this.#action = null;
			this.#notify();
		}
	}
	recheck(): void {
		if (this.#closed) {
			throw new Error('Unavailable');
		}
		this.#latch();
		this.#dirty = true;
		this.#schedule();
	}
	openWindow(id: string, name: string): void {
		this.#assertIdle();
		if (
			this.#windows.size >= this.#limits.windows ||
			this.#windows.has(id) ||
			!id.trim() ||
			!name.trim() ||
			!id.isWellFormed() ||
			!name.isWellFormed() ||
			new TextEncoder().encode(id).length > 256 ||
			new TextEncoder().encode(name).length > 256
		) {
			throw new Error('Invalid window or capacity');
		}
		const owner = this.#hostOperation(
			() =>
				new EnablementLiveWindow(
					id,
					name,
					this.#confirmed.catalog,
					this.#options.entries,
					(recordSetup) =>
						this.#options.createAssembly({ windowId: id, recordSetup, diagnostics: () => {} }),
					(external) => this.#changed(external),
					this.#limits,
				),
		);
		this.#windows.set(id, owner);
		try {
			this.#hostOperation(() => owner.initialize());
		} catch (error) {
			try {
				this.closeWindow(id);
			} catch {
				/* Failed cleanup retains this owner and its reserved capacity. */
			}
			this.#advance();
			throw error;
		}
		this.#advance();
		this.recheck();
	}
	openProject(windowId: string, projectId: string): ProjectReference {
		this.#assertIdle();
		const project = this.#confirmed.projects.find((value) => value.id === projectId);
		if (!project) {
			throw new Error('Unknown registration');
		}
		const owner = this.#owner(windowId);
		const reference = this.#hostOperation(() => owner.open(project.id, project.name));
		this.#advance();
		this.recheck();
		return reference;
	}
	#owner(id: string): EnablementLiveWindow<Presentation> {
		const owner = this.#windows.get(id);
		if (!owner) {
			throw new Error('Unknown window');
		}
		return owner;
	}
	closeProject(windowId: string, openingId: string): void {
		const close = () => {
			const owner = this.#owner(windowId);
			try {
				this.#hostOperation(() => owner.close(openingId));
			} finally {
				this.#external = true;
				this.#dirty = true;
				this.#advance();
				this.#schedule();
			}
		};
		if (this.#operation) {
			const key = JSON.stringify([windowId, openingId]);
			if (!this.#windows.get(windowId)?.openings.has(openingId)) {
				throw new Error('Stale opening');
			}
			this.#deferred.set(key, () => {
				if (this.#windows.get(windowId)?.openings.has(openingId)) {
					close();
				}
			});
			return;
		}
		close();
	}
	closeWindow(windowId: string): void {
		if (this.#closingWindows.has(windowId)) {
			return;
		}
		const close = () => {
			const owner = this.#owner(windowId);
			this.#closingWindows.add(windowId);
			try {
				this.#hostOperation(() => {
					owner.dispose();
					this.#windows.delete(windowId);
				});
			} finally {
				this.#closingWindows.delete(windowId);
				this.#external = true;
				this.#dirty = true;
				this.#advance();
				this.#schedule();
			}
		};
		if (this.#operation) {
			this.#owner(windowId);
			this.#deferred.set(JSON.stringify([windowId, null]), () => {
				if (this.#windows.has(windowId)) {
					close();
				}
			});
			return;
		}
		close();
	}
	selectProject(windowId: string, openingId: string | null): void {
		if (this.#operation || this.#closed) {
			throw new Error('Busy');
		}
		const owner = this.#owner(windowId);
		const reference = openingId === null ? null : owner.openings.get(openingId);
		if (reference === undefined) {
			throw new Error('Stale opening');
		}
		this.#hostOperation(() => owner.bridge.host.selectProject(reference));
	}
	snapshot(): EnablementLiveSnapshot<Snapshot> {
		const planning = this.#validatedCapture();
		return freezePlanningData({
			planning: planning ?? this.#lastPlanning,
			planningCurrent: planning !== null,
			pending: this.#action !== null,
			unavailable:
				this.#unavailable ||
				!this.#options.source.available ||
				[...this.#windows.values()].some(
					(owner) => !owner.ready || !owner.bridge.host.setupObservationHealthy,
				),
			closed: this.#closed,
			result: this.#result,
		});
	}
	subscribe(listener: (snapshot: EnablementLiveSnapshot<Snapshot>) => void): () => void {
		if (this.#listener || this.#closed) {
			throw new Error('Subscriber capacity or closed');
		}
		this.#listener = listener;
		try {
			listener(this.snapshot());
		} catch {
			this.#listener = null;
			throw new Error('Status delivery failed');
		}
		return () => {
			if (this.#listener === listener) {
				this.#listener = null;
			}
		};
	}
	#notify(): void {
		if (this.#delivery || this.#closed) {
			return;
		}
		this.#delivery = true;
		queueMicrotask(() => {
			this.#delivery = false;
			if (this.#closed || !this.#listener) {
				return;
			}
			try {
				this.#listener(this.snapshot());
			} catch {
				this.#listener = null;
			}
		});
	}
	shutdown(): Promise<void> {
		if (this.#shutdown) {
			return this.#shutdown;
		}
		this.#closed = true;
		this.#review = null;
		this.#listener = null;
		const drain = async () => {
			await this.#pending;
			// A setup callback can request shutdown; teardown runs after its stack returns.
			await Promise.resolve();
			for (const id of [...this.#windows.keys()]) {
				if (this.#windows.has(id)) {
					this.closeWindow(id);
				}
			}
			this.#release();
		};
		this.#shutdown = drain();
		return this.#shutdown;
	}
}
