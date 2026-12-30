import type {
	ManifestRuntimeCatalog,
	ManifestRuntimeIdentity,
	ManifestRuntimeBlocker,
} from '../../manifest/manifest-runtime-catalog';

// Private planning data. None of these records authorizes execution or native access.
export type ApplicationChoice = 'enabled' | 'disabled' | 'unconfigured';
export type ProjectChoice = 'inherit' | 'enabled' | 'disabled';
export type EnablementContextTarget = ManifestRuntimeIdentity & {
	readonly projectId: string | null;
};
export type EnablementInstanceTarget = EnablementContextTarget & {
	readonly windowId: string;
	readonly openingId: string | null;
};
export type EnablementGate = 'scope-review' | 'permission' | 'entry-unavailable';
export type EnablementInstance = EnablementInstanceTarget & {
	readonly status: 'inactive' | 'active' | 'failed';
	readonly activationId: string | null;
	readonly unavailableRequiredPublications: readonly {
		readonly alias: string;
		readonly activationId: string;
	}[];
	readonly history: {
		readonly blocked: boolean;
		readonly setup: 'not-run' | 'succeeded' | 'failed';
	};
};
export type EnablementSnapshot = {
	readonly complete: true;
	readonly source: { readonly association: string; readonly revision: number };
	readonly catalog: ManifestRuntimeCatalog;
	readonly artifacts: readonly {
		readonly packageId: string;
		readonly artifactId: string;
		readonly version: string;
		readonly fingerprint: string;
	}[];
	readonly projects: readonly { readonly id: string; readonly name: string }[];
	readonly windows: readonly {
		readonly id: string;
		readonly name: string;
		readonly openings: readonly { readonly id: string; readonly projectId: string }[];
	}[];
	readonly applications: readonly (ManifestRuntimeIdentity & {
		readonly choice: ApplicationChoice;
	})[];
	readonly overrides: readonly (ManifestRuntimeIdentity & {
		readonly projectId: string;
		readonly choice: ProjectChoice;
	})[];
	readonly prerequisites: readonly (EnablementContextTarget & {
		readonly blockers: readonly EnablementGate[];
	})[];
	readonly instances: readonly EnablementInstance[];
	readonly retryPolicy: 'automatic' | 'manual';
};
export type PlanningCatalog = Pick<
	ManifestRuntimeCatalog,
	'supportedProfiles' | 'packages' | 'components' | 'resolution'
>;
export type PlanningFacts = Omit<EnablementSnapshot, 'catalog' | 'artifacts'> & {
	readonly catalog: PlanningCatalog;
};
export type BundledPlanningSnapshot = PlanningFacts & {
	readonly provenance: { readonly kind: 'bundled'; readonly catalog: PlanningCatalog };
};
export type PlanningSnapshot = EnablementSnapshot | BundledPlanningSnapshot;

export type EnablementRequest =
	| {
			readonly kind: 'application-choice';
			readonly component: ManifestRuntimeIdentity;
			readonly choice: Exclude<ApplicationChoice, 'unconfigured'>;
	  }
	| {
			readonly kind: 'project-choice';
			readonly component: ManifestRuntimeIdentity;
			readonly projectId: string;
			readonly choice: ProjectChoice;
	  }
	| { readonly kind: 'retry'; readonly instance: EnablementInstanceTarget }
	| { readonly kind: 'recheck' };
export type EnablementChoiceChange = {
	readonly component: ManifestRuntimeIdentity;
	readonly projectId: string | null;
	readonly before: ApplicationChoice | ProjectChoice;
	readonly after: 'enabled' | 'disabled' | 'inherit';
	readonly reason: 'requested' | 'required-provider';
};
export type EnablementBlocker =
	| {
			readonly code:
				| 'disabled'
				| 'unconfigured'
				| EnablementGate
				| 'native-unavailable'
				| 'styles-unavailable'
				| 'manual-retry'
				| 'activation-failed';
	  }
	| {
			readonly code: 'required-publication';
			readonly alias: string;
			readonly provider: EnablementContextTarget;
	  }
	| { readonly code: 'static'; readonly reasons: readonly ManifestRuntimeBlocker[] }
	| { readonly code: 'required-provider'; readonly provider: EnablementContextTarget };
export type EnablementContextPreview = EnablementContextTarget & {
	readonly displayName: string;
	readonly projectName: string | null;
	readonly applicationChoice: ApplicationChoice;
	readonly projectChoice: ProjectChoice | null;
	readonly before: ApplicationChoice;
	readonly effective: ApplicationChoice;
	readonly blockers: readonly EnablementBlocker[];
	readonly required: readonly EnablementContextTarget[];
};
export type EnablementInstancePreview = EnablementInstanceTarget & {
	readonly windowName: string;
	readonly observed: EnablementInstance;
	readonly blockers: readonly EnablementBlocker[];
	readonly action: 'start' | 'stop' | 'none';
};
export type EnablementPreview = {
	readonly source: EnablementSnapshot['source'];
	readonly request: EnablementRequest;
	readonly changes: readonly EnablementChoiceChange[];
	readonly contexts: readonly EnablementContextPreview[];
	readonly instances: readonly EnablementInstancePreview[];
	readonly starts: readonly EnablementInstanceTarget[];
	readonly stops: readonly EnablementInstanceTarget[];
	readonly requiresConsent: boolean;
};
export type EnablementReviewComparison = {
	readonly status: 'unchanged' | 'review-required';
	readonly reason: 'same-input' | 'association-changed' | 'revision-changed';
	readonly preview: EnablementPreview;
};

export const ENABLEMENT_PLANNER_LIMITS = Object.freeze({
	packages: 4,
	components: 8,
	windows: 2,
	openingsPerWindow: 2,
	slotsPerWindow: 16,
	projects: 4,
});
export const componentKey = (value: ManifestRuntimeIdentity) =>
	JSON.stringify([value.packageId, value.componentId]);
export const contextKey = (value: EnablementContextTarget) =>
	JSON.stringify([value.packageId, value.componentId, value.projectId]);
export const instanceKey = (value: EnablementInstanceTarget) =>
	JSON.stringify([
		value.packageId,
		value.componentId,
		value.projectId,
		value.windowId,
		value.openingId,
	]);

export function freezePlanningData<T>(value: T): T {
	if (value !== null && typeof value === 'object') {
		for (const child of Object.values(value)) {
			freezePlanningData(child);
		}
		Object.freeze(value);
	}
	return value;
}
