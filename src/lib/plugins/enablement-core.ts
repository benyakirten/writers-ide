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
		const snapshot = captureBundledPlanningSnapshot(options.source.read());
		if (
			options.entries.length !== 2 ||
			snapshot.catalog.components.some(
				(component) =>
					!options.entries.some(
						(entry) =>
							entry.packageId === component.packageId &&
							entry.componentId === component.componentId &&
							entry.entry === component.entry,
					),
			)
		) {
			throw new Error('Bundled session requires both static entry registrations');
		}
		super({
			...options,
			capture: captureBundledPlanningSnapshot,
			retryRequiredFailures: false,
			limits: { windows: 1, slotsPerWindow: 2, openingsPerWindow: 0 },
		});
	}
}
