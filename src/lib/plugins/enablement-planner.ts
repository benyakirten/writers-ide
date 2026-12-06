import type { ManifestRuntimeComponent, ManifestRuntimeIdentity } from './manifest-runtime-catalog';
import {
	componentKey,
	contextKey,
	instanceKey,
	freezePlanningData,
	type ApplicationChoice,
	type ProjectChoice,
	type EnablementBlocker,
	type EnablementChoiceChange,
	type EnablementContextTarget,
	type EnablementContextPreview,
	type EnablementInstanceTarget,
	type EnablementInstancePreview,
	type EnablementPreview,
	type EnablementRequest,
	type EnablementReviewComparison,
	type EnablementSnapshot,
	type PlanningSnapshot,
} from './enablement-planner-model';
import { captureEnablementRequest, captureEnablementSnapshot } from './enablement-planner-snapshot';

type Context = {
	target: EnablementContextTarget;
	component: ManifestRuntimeComponent;
	applicationChoice: ApplicationChoice;
	projectChoice: ProjectChoice | null;
	before: ApplicationChoice;
	required: Context[];
	blockers: EnablementBlocker[];
};
type Instance = {
	preview: EnablementInstancePreview;
	required: Instance[];
};

function identity(value: ManifestRuntimeIdentity): ManifestRuntimeIdentity {
	return { packageId: value.packageId, componentId: value.componentId };
}
function effective(context: Context): ApplicationChoice {
	return context.projectChoice === null || context.projectChoice === 'inherit'
		? context.applicationChoice
		: context.projectChoice;
}
function instanceTarget(value: EnablementInstanceTarget): EnablementInstanceTarget {
	return {
		...identity(value),
		projectId: value.projectId,
		windowId: value.windowId,
		openingId: value.openingId,
	};
}

// Compare captured facts, not presentation text. Artifact fingerprints and full versions
// remain part of this value even though display names and descriptions do not.
function planningFacts(snapshot: PlanningSnapshot): string {
	const catalog = snapshot.catalog;
	const packages = catalog.packages.map(({ packageId, version }) => ({ packageId, version }));
	function declarationFacts(component: ManifestRuntimeComponent) {
		const { displayName: _displayName, description: _description, ...facts } = component;
		return facts;
	}
	const components = catalog.components.map(declarationFacts);
	const projects = snapshot.projects.map(({ id }) => ({ id }));
	const windows = snapshot.windows.map(({ id, openings }) => ({ id, openings }));
	return JSON.stringify({
		...snapshot,
		catalog: { ...catalog, packages, components },
		projects,
		windows,
	});
}

function createContexts(snapshot: PlanningSnapshot): Map<string, Context> {
	const contexts = new Map<string, Context>();
	for (const prerequisite of snapshot.prerequisites) {
		const key = componentKey(prerequisite);
		const component = snapshot.catalog.components.find((value) => componentKey(value) === key)!;
		const applicationChoice = snapshot.applications.find(
			(value) => componentKey(value) === key,
		)!.choice;
		const projectChoice =
			component.scope === 'application'
				? null
				: snapshot.overrides.find((value) => contextKey(value) === contextKey(prerequisite))!
						.choice;
		const target = { ...identity(component), projectId: prerequisite.projectId };
		const context: Context = {
			target,
			component,
			applicationChoice,
			projectChoice,
			before: applicationChoice,
			required: [],
			blockers: [],
		};
		context.before = effective(context);
		contexts.set(contextKey(target), context);
	}
	for (const context of contexts.values()) {
		const resolved = snapshot.catalog.resolution.components.find(
			(value) => componentKey(value) === componentKey(context.component),
		)!;
		for (const edge of context.component.dependencies) {
			if (edge.optional) {
				continue;
			}
			const resolution = resolved.dependencies.find((value) => value.alias === edge.alias)!;
			if (resolution.issues.length !== 0) {
				continue;
			}
			const projectId = resolution.binding === 'same-window' ? null : context.target.projectId;
			if (resolution.binding !== 'same-window' && resolution.binding !== 'same-project-opening') {
				throw new Error('Inconsistent required dependency binding');
			}
			const provider = contexts.get(contextKey({ ...edge.provider, projectId }));
			if (!provider) {
				throw new Error('Inconsistent required provider context');
			}
			context.required.push(provider);
		}
	}
	return contexts;
}

function composeChoices(
	snapshot: PlanningSnapshot,
	request: EnablementRequest,
	contexts: Map<string, Context>,
): { changes: EnablementChoiceChange[]; candidates: Set<Context> } {
	const changes: EnablementChoiceChange[] = [];
	const candidates = new Set<Context>();
	if (request.kind === 'retry' || request.kind === 'recheck') {
		return { changes, candidates };
	}
	const requestedKey = componentKey(request.component);
	const roots: Context[] = [];
	for (const context of contexts.values()) {
		if (componentKey(context.component) === requestedKey) {
			if (request.kind === 'application-choice') {
				context.applicationChoice = request.choice;
				if (context.projectChoice === null || context.projectChoice === 'inherit') {
					roots.push(context);
				}
			} else if (context.target.projectId === request.projectId) {
				context.projectChoice = request.choice;
				roots.push(context);
			}
		}
	}
	const projectId = request.kind === 'application-choice' ? null : request.projectId;
	const before =
		request.kind === 'application-choice'
			? snapshot.applications.find((value) => componentKey(value) === requestedKey)!.choice
			: snapshot.overrides.find(
					(value) => componentKey(value) === requestedKey && value.projectId === projectId,
				)!.choice;
	if (before !== request.choice) {
		changes.push({
			component: request.component,
			projectId,
			before,
			after: request.choice,
			reason: 'requested',
		});
	}
	const reviewedRequirements = new Set<Context>();
	function includeRequired(context: Context): void {
		if (reviewedRequirements.has(context)) {
			return;
		}
		reviewedRequirements.add(context);
		if (effective(context) !== 'enabled') {
			return;
		}
		const resolved = snapshot.catalog.resolution.components.find(
			(value) => componentKey(value) === componentKey(context.component),
		)!;
		if (resolved.blockers.length !== 0) {
			return;
		}
		for (const provider of context.required) {
			if (effective(provider) !== 'enabled') {
				const application = provider.component.scope === 'application';
				const before = application ? provider.applicationChoice : provider.projectChoice!;
				changes.push({
					component: identity(provider.component),
					projectId: application ? null : provider.target.projectId,
					before,
					after: 'enabled',
					reason: 'required-provider',
				});
				if (application) {
					provider.applicationChoice = 'enabled';
				} else {
					provider.projectChoice = 'enabled';
				}
			}
			includeRequired(provider);
		}
	}
	for (const root of roots) {
		candidates.add(root);
		includeRequired(root);
	}
	// Only changed intent seeds dependent reconciliation. Unchanged prerequisites
	// are selected later through the exact consumer window/opening instance.
	const impact = new Set<Context>();
	for (const context of contexts.values()) {
		if (context.before !== effective(context)) {
			impact.add(context);
			candidates.add(context);
		}
	}
	let added = true;
	while (added) {
		added = false;
		for (const context of contexts.values()) {
			if (!impact.has(context) && context.required.some((value) => impact.has(value))) {
				impact.add(context);
				candidates.add(context);
				added = true;
			}
		}
	}

	return { changes, candidates };
}

function populateBlockers(snapshot: PlanningSnapshot, contexts: Map<string, Context>): void {
	for (const context of contexts.values()) {
		const choice = effective(context);
		if (choice !== 'enabled') {
			context.blockers.push({ code: choice });
		}
		const resolved = snapshot.catalog.resolution.components.find(
			(value) => componentKey(value) === componentKey(context.component),
		)!;
		if (resolved.blockers.length !== 0) {
			context.blockers.push({ code: 'static', reasons: resolved.blockers });
		}
		const prerequisite = snapshot.prerequisites.find(
			(value) => contextKey(value) === contextKey(context.target),
		)!;
		for (const code of prerequisite.blockers) {
			context.blockers.push({ code });
		}
		if (context.component.permissions.length !== 0) {
			context.blockers.push({ code: 'native-unavailable' });
		}
		if (context.component.styles.length !== 0) {
			context.blockers.push({ code: 'styles-unavailable' });
		}
	}
	// Fixed-point propagation handles supplied cycle groups without recursive evaluation.
	for (let pass = 0; pass < contexts.size; pass++) {
		for (const context of contexts.values()) {
			for (const provider of context.required) {
				const alreadyReported = context.blockers.some(
					(value) =>
						value.code === 'required-provider' &&
						contextKey(value.provider) === contextKey(provider.target),
				);
				if (provider.blockers.length !== 0 && !alreadyReported) {
					context.blockers.push({ code: 'required-provider', provider: provider.target });
				}
			}
		}
	}
}

function planInstances(
	snapshot: PlanningSnapshot,
	request: EnablementRequest,
	contexts: Map<string, Context>,
	candidates: Set<Context>,
	retryRequiredFailures: boolean,
): {
	instances: EnablementInstancePreview[];
	starts: EnablementInstanceTarget[];
	stops: EnablementInstanceTarget[];
} {
	const instances = new Map<string, Instance>();
	for (const observed of snapshot.instances) {
		const context = contexts.get(contextKey(observed))!;
		const preview: EnablementInstancePreview = {
			...instanceTarget(observed),
			windowName: snapshot.windows.find((value) => value.id === observed.windowId)!.name,
			observed,
			blockers: [...context.blockers],
			action: 'none',
		};
		instances.set(instanceKey(observed), { preview, required: [] });
	}
	for (const instance of instances.values()) {
		const context = contexts.get(contextKey(instance.preview))!;
		for (const provider of context.required) {
			const target = {
				...provider.target,
				windowId: instance.preview.windowId,
				openingId: provider.target.projectId === null ? null : instance.preview.openingId,
			};
			instance.required.push(instances.get(instanceKey(target))!);
		}
	}
	const explicit = new Set<Instance>();
	function includeRetry(instance: Instance): void {
		const context = contexts.get(contextKey(instance.preview))!;
		if (explicit.has(instance) || effective(context) !== 'enabled') {
			return;
		}
		explicit.add(instance);
		for (const provider of instance.required) {
			// Bundled exact Retry must not clear another component's setup failure.
			if (!retryRequiredFailures && provider.preview.observed.history.setup === 'failed') {
				continue;
			}
			includeRetry(provider);
		}
	}
	if (request.kind === 'retry') {
		includeRetry(instances.get(instanceKey(request.instance))!);
	}
	const selectedInstances = new Set<Instance>();
	const includedRequirements = new Set<Instance>();
	function includeEnabledRequirements(instance: Instance): void {
		const context = contexts.get(contextKey(instance.preview))!;
		if (includedRequirements.has(instance) || effective(context) !== 'enabled') {
			return;
		}
		includedRequirements.add(instance);
		selectedInstances.add(instance);
		for (const provider of instance.required) {
			includeEnabledRequirements(provider);
		}
	}
	for (const instance of instances.values()) {
		const context = contexts.get(contextKey(instance.preview))!;
		if (request.kind === 'recheck') {
			selectedInstances.add(instance);
		} else if (request.kind === 'retry') {
			if (explicit.has(instance)) {
				selectedInstances.add(instance);
			}
		} else if (candidates.has(context)) {
			selectedInstances.add(instance);
			// Requirements do not widen a consumer request to other windows. Only
			// direct requests and changed-impact contexts select all their instances.
			includeEnabledRequirements(instance);
		}
	}
	for (const instance of instances.values()) {
		const observed = instance.preview.observed;
		const blockers = [...instance.preview.blockers];
		const context = contexts.get(contextKey(observed))!;
		for (const publication of observed.unavailableRequiredPublications) {
			const edge = context.component.dependencies.find(
				(value) => value.alias === publication.alias,
			)!;
			const provider = instance.required.find(
				(value) => componentKey(value.preview) === componentKey(edge.provider),
			)!;
			blockers.push({
				code: 'required-publication',
				alias: publication.alias,
				provider: contexts.get(contextKey(provider.preview))!.target,
			});
		}
		if (observed.status !== 'active' && !explicit.has(instance)) {
			if (observed.history.setup === 'failed') {
				blockers.push({ code: 'activation-failed' });
			} else if (observed.history.blocked && snapshot.retryPolicy === 'manual') {
				blockers.push({ code: 'manual-retry' });
			}
		}
		instance.preview = { ...instance.preview, blockers };
	}
	for (let pass = 0; pass < instances.size; pass++) {
		for (const instance of instances.values()) {
			const blockers = [...instance.preview.blockers];
			for (const provider of instance.required) {
				const alreadyReported = blockers.some(
					(value) =>
						value.code === 'required-provider' &&
						contextKey(value.provider) === contextKey(provider.preview),
				);
				if (provider.preview.blockers.length !== 0 && !alreadyReported) {
					blockers.push({
						code: 'required-provider',
						provider: contexts.get(contextKey(provider.preview))!.target,
					});
				}
			}
			instance.preview = { ...instance.preview, blockers };
		}
	}
	const starts: EnablementInstanceTarget[] = [];
	const stops: EnablementInstanceTarget[] = [];
	const visited = new Set<Instance>();
	const visiting = new Set<Instance>();
	const ordered: Instance[] = [];
	function visit(instance: Instance): void {
		if (visited.has(instance)) {
			return;
		}
		if (visiting.has(instance)) {
			if (!instance.preview.blockers.some((value) => value.code === 'static')) {
				throw new Error('Inconsistent unreported required dependency cycle');
			}
			return;
		}
		visiting.add(instance);
		for (const provider of instance.required) {
			visit(provider);
		}
		visiting.delete(instance);
		visited.add(instance);
		ordered.push(instance);
	}
	for (const instance of instances.values()) {
		visit(instance);
	}
	for (const instance of ordered) {
		if (!selectedInstances.has(instance)) {
			continue;
		}
		const { observed, blockers } = instance.preview;
		if (observed.status !== 'active' && blockers.length === 0) {
			instance.preview = { ...instance.preview, action: 'start' };
			starts.push(instanceTarget(instance.preview));
		} else if (observed.status === 'active' && blockers.length !== 0 && request.kind !== 'retry') {
			instance.preview = { ...instance.preview, action: 'stop' };
		}
	}
	// A prerequisite candidate can itself need to stop. Close every such stop
	// over active dependents, even when they were outside the start candidates.
	// Provider-first traversal propagates the complete stop closure in one pass.
	for (const instance of ordered) {
		if (instance.preview.observed.status !== 'active') {
			continue;
		}
		const stoppingProvider = instance.required.some(
			(provider) => provider.preview.action === 'stop',
		);
		if (stoppingProvider) {
			instance.preview = { ...instance.preview, action: 'stop' };
		}
	}
	for (const instance of ordered.toReversed()) {
		if (instance.preview.action === 'stop') {
			stops.push(instanceTarget(instance.preview));
		}
	}
	const previews = Array.from(instances.values(), (value) => value.preview);
	return { instances: previews, starts, stops };
}

/** Internal, bounded planning only. Captured records confer no execution authority. */
export class EnablementPlanner<Snapshot extends PlanningSnapshot = EnablementSnapshot> {
	readonly #snapshot: Snapshot;
	readonly #facts: string;
	readonly #retryRequiredFailures: boolean;
	readonly #issued = new WeakSet<EnablementPreview>();

	constructor(
		input: unknown,
		capture: string | ((input: unknown) => Snapshot),
		retryRequiredFailures = true,
	) {
		this.#snapshot =
			typeof capture === 'string'
				? (captureEnablementSnapshot(input, capture) as Snapshot)
				: capture(input);
		this.#retryRequiredFailures = retryRequiredFailures;
		this.#facts = JSON.stringify({
			retryRequiredFailures,
			snapshot: planningFacts(this.#snapshot),
		});
	}

	get snapshot(): Snapshot {
		return this.#snapshot;
	}

	preview(input: unknown): EnablementPreview {
		const snapshot = this.#snapshot;
		const request = captureEnablementRequest(input, snapshot);
		const contexts = createContexts(snapshot);
		const { changes, candidates } = composeChoices(snapshot, request, contexts);
		populateBlockers(snapshot, contexts);
		const runtime = planInstances(
			snapshot,
			request,
			contexts,
			candidates,
			this.#retryRequiredFailures,
		);
		const contextPreviews: EnablementContextPreview[] = [];
		for (const context of contexts.values()) {
			contextPreviews.push({
				...context.target,
				displayName: context.component.displayName,
				projectName:
					snapshot.projects.find((value) => value.id === context.target.projectId)?.name ?? null,
				applicationChoice: context.applicationChoice,
				projectChoice: context.projectChoice,
				before: context.before,
				effective: effective(context),
				blockers: context.blockers,
				required: context.required.map((value) => value.target),
			});
		}
		const providerChanges = changes.some((value) => value.reason === 'required-provider');
		function isCascadeStop(value: EnablementInstancePreview): boolean {
			if (value.action !== 'stop') {
				return false;
			}
			if (request.kind === 'application-choice' || request.kind === 'project-choice') {
				const requestedComponent = componentKey(value) === componentKey(request.component);
				const requestedScope =
					request.kind === 'application-choice' || value.projectId === request.projectId;
				if (requestedComponent && requestedScope) {
					return false;
				}
			}
			return value.blockers.some((blocker) => blocker.code === 'required-provider');
		}
		const cascadeStops = runtime.instances.some(isCascadeStop);
		const preview = freezePlanningData({
			source: snapshot.source,
			request,
			changes,
			contexts: contextPreviews,
			...runtime,
			requiresConsent: providerChanges || cascadeStops,
		});
		this.#issued.add(preview);
		return preview;
	}

	compare(
		issuedPreview: EnablementPreview,
		currentPlanner: EnablementPlanner<PlanningSnapshot>,
	): EnablementReviewComparison {
		if (!this.#issued.has(issuedPreview)) {
			throw new Error('Preview was not issued by this enablement planner');
		}
		if (!(currentPlanner instanceof EnablementPlanner)) {
			throw new Error('Expected a captured enablement planner');
		}
		const previous = this.#snapshot.source;
		const current = currentPlanner.#snapshot.source;
		let reason: EnablementReviewComparison['reason'] = 'same-input';
		const previousCatalog =
			'provenance' in this.#snapshot ? this.#snapshot.provenance.catalog : null;
		const currentCatalog =
			'provenance' in currentPlanner.#snapshot ? currentPlanner.#snapshot.provenance.catalog : null;
		if (previous.association !== current.association || previousCatalog !== currentCatalog) {
			reason = 'association-changed';
		} else if (current.revision < previous.revision) {
			throw new Error('Enablement source revision moved backwards');
		} else if (current.revision !== previous.revision) {
			reason = 'revision-changed';
		} else if (this.#facts !== currentPlanner.#facts) {
			throw new Error('Inconsistent planning facts under the same source revision');
		}
		return freezePlanningData({
			status: reason === 'same-input' ? 'unchanged' : 'review-required',
			reason,
			preview: currentPlanner.preview(issuedPreview.request),
		});
	}
}
