import { EnablementPlanner } from './enablement-planner';
import { EnablementLiveCoordinator, type EnablementLiveOptions } from './enablement-live';
import { captureBundledPlanningSnapshot } from './enablement-core-snapshot';
import type { BundledPlanningSnapshot } from './enablement-planner-model';

export { captureBundledPlanningCatalog } from './enablement-core-catalog';
export { captureBundledPlanningSnapshot } from './enablement-core-snapshot';
export type {
	EnablementSource,
	LiveSourceEvent,
	LiveWriteAdmission,
	LiveWriteResult,
} from './enablement-source-contract';
export type {
	PlanningCatalog,
	PlanningSnapshot,
	BundledPlanningSnapshot,
	EnablementPreview,
	EnablementRequest,
} from './enablement-planner-model';
export type {
	EnablementClosePreparation,
	EnablementLiveResult,
	EnablementLiveSnapshot,
} from './enablement-live';

export class BundledEnablementPlanner extends EnablementPlanner<BundledPlanningSnapshot> {
	constructor(input: unknown) {
		super(input, captureBundledPlanningSnapshot, false);
	}
}

export type EnablementCoreOptions<Presentation> = Omit<
	EnablementLiveOptions<Presentation, BundledPlanningSnapshot>,
	'capture' | 'limits' | 'retryRequiredFailures'
>;

/** Reviewed execution for the fixed bundled session. Uses the same live algorithm as fixtures. */
export class EnablementCoreCoordinator<Presentation = unknown> extends EnablementLiveCoordinator<
	Presentation,
	BundledPlanningSnapshot
> {
	constructor(options: EnablementCoreOptions<Presentation>) {
		const { catalog } = captureBundledPlanningSnapshot(options.source.read());
		const slotCount = catalog.components.length;
		if (
			options.entries.length !== slotCount ||
			catalog.components.some(
				(component) =>
					!options.entries.some(
						(entry) =>
							entry.packageId === component.packageId &&
							entry.componentId === component.componentId &&
							entry.entry === component.entry,
					),
			)
		) {
			throw new Error('Bundled session static entries must match the catalog exactly');
		}
		function capture(input: unknown): BundledPlanningSnapshot {
			const snapshot = captureBundledPlanningSnapshot(input);
			if (snapshot.catalog !== catalog) {
				throw new Error('Bundled session catalog changed');
			}
			return snapshot;
		}
		super({
			...options,
			capture,
			retryRequiredFailures: false,
			limits: { windows: 1, slotsPerWindow: slotCount, openingsPerWindow: 0 },
		});
	}
}
