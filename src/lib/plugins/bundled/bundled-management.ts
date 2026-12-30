import type {
	BundledPlanningSnapshot,
	EnablementLiveResult,
	EnablementLiveSnapshot,
	EnablementPreview,
	EnablementRequest,
} from '../enablement/core/enablement-core';

export type BundledManagementSnapshot = EnablementLiveSnapshot<BundledPlanningSnapshot> & {
	adapterErrors: readonly { placementId: string; message: string }[];
};

// Private application contract. The workspace owner retains admitted actions and their latest result.
export interface BundledPluginManagement {
	snapshot(): BundledManagementSnapshot;
	subscribe(listener: (snapshot: BundledManagementSnapshot) => void): () => void;
	review(request: EnablementRequest): EnablementPreview;
	confirm(preview: EnablementPreview, options: { consent: boolean }): Promise<EnablementLiveResult>;
	cancelReview(): void;
}
