import { capturePlanningFacts } from './enablement-planner-snapshot';
import { isBundledPlanningCatalog } from './enablement-core-catalog';
import { freezePlanningData, type BundledPlanningSnapshot } from './enablement-planner-model';

function record(input: unknown, fields: readonly string[]): Record<string, unknown> {
	if (
		input === null ||
		typeof input !== 'object' ||
		![Object.prototype, null].includes(Object.getPrototypeOf(input))
	) {
		throw new Error('Invalid bundled planning record');
	}
	const keys = Reflect.ownKeys(input);
	if (
		keys.length !== fields.length ||
		keys.some((key) => typeof key !== 'string' || !fields.includes(key))
	) {
		throw new Error('Unexpected bundled planning fields');
	}
	const result: Record<string, unknown> = Object.create(null);
	for (const field of fields) {
		const descriptor = Object.getOwnPropertyDescriptor(input, field);
		if (!descriptor || !('value' in descriptor)) {
			throw new Error('Invalid bundled planning accessor');
		}
		result[field] = descriptor.value;
	}
	return result;
}

/** Separate boundary for the fixed bundled catalog and session facts. */
export function captureBundledPlanningSnapshot(input: unknown): BundledPlanningSnapshot {
	const row = record(input, [
		'complete',
		'source',
		'catalog',
		'provenance',
		'projects',
		'windows',
		'applications',
		'overrides',
		'prerequisites',
		'instances',
		'retryPolicy',
	]);
	const provenance = record(row.provenance, ['kind', 'catalog']);
	if (
		!isBundledPlanningCatalog(row.catalog) ||
		provenance.kind !== 'bundled' ||
		provenance.catalog !== row.catalog
	) {
		throw new Error('Unknown bundled catalog provenance');
	}
	const facts = capturePlanningFacts(
		{
			complete: row.complete,
			source: row.source,
			projects: row.projects,
			windows: row.windows,
			applications: row.applications,
			overrides: row.overrides,
			prerequisites: row.prerequisites,
			instances: row.instances,
			retryPolicy: row.retryPolicy,
		},
		row.catalog,
	);
	if (
		facts.projects.length ||
		facts.overrides.length ||
		facts.windows.length > 1 ||
		facts.windows.some((window) => window.openings.length) ||
		facts.instances.length > row.catalog.components.length ||
		facts.retryPolicy !== 'automatic' ||
		facts.applications.some((row) => row.choice === 'unconfigured')
	) {
		throw new Error('Bundled session bounds or policy');
	}
	return freezePlanningData({
		...facts,
		provenance: { kind: 'bundled' as const, catalog: row.catalog },
	});
}
