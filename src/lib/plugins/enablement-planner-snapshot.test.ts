// @vitest-environment node
import { describe, expect, it } from 'vitest';
import type { ManifestRuntimeCatalog, ManifestRuntimeComponent } from './manifest-runtime-catalog';
import {
	componentKey,
	contextKey,
	instanceKey,
	type EnablementSnapshot,
} from './enablement-planner-model';
import { captureEnablementRequest, captureEnablementSnapshot } from './enablement-planner-snapshot';

const caseId = 'enablement-capture';
type Path = readonly (string | number)[];
function record(value: unknown): Record<string | number, unknown> {
	return value as Record<string | number, unknown>;
}
function at(value: unknown, path: Path): unknown {
	for (const part of path) {
		value = record(value)[part];
	}
	return value;
}
function set(value: unknown, path: Path, replacement: unknown): void {
	record(at(value, path.slice(0, -1)))[path[path.length - 1]] = replacement;
}
function list(value: unknown, path: Path): unknown[] {
	return at(value, path) as unknown[];
}
// No dependency edges: these catalogs exercise capture, not SemVer or resolver behavior.
function fixture(
	packageCount = 1,
	componentCount = 2,
	projectCount = 2,
	windowCount = 2,
	openings = 1,
	allProject = false,
): EnablementSnapshot {
	const packages = Array.from({ length: packageCount }, (_, index) => ({
		packageId: `package-${index}`,
		version: '1.2.3-preview+exact',
		displayName: `Package ${index}`,
		description: 'Fixture',
	}));
	const components: ManifestRuntimeComponent[] = Array.from(
		{ length: componentCount },
		(_, index) => ({
			packageId: packages[index % packageCount].packageId,
			componentId: `component-${index}`,
			displayName: `Component ${index}`,
			description: 'Fixture',
			scope: allProject || index !== 0 ? 'project' : 'application',
			entry: 'entry.js',
			styles: [],
			runtimeProfile: 'fixture-v1',
			defaultEnabled: true,
			capabilities: [],
			permissions: [],
			provides: [],
			commands: [],
			dependencies: [],
		}),
	);
	const catalog: ManifestRuntimeCatalog = {
		schemaVersion: 1,
		caseId,
		supportedProfiles: ['fixture-v1'],
		packages,
		fingerprints: packages.map((value) => ({ packageId: value.packageId, sha256: 'a'.repeat(64) })),
		components,
		resolution: {
			components: components.map((value) => ({
				packageId: value.packageId,
				componentId: value.componentId,
				blockers: [],
				dependencies: [],
			})),
			requiredOrder: components.map((value) => ({
				packageId: value.packageId,
				componentId: value.componentId,
			})),
			requiredCycles: [],
		},
	};
	const projects = Array.from({ length: projectCount }, (_, index) => ({
		id: `project-${index}`,
		name: `Project ${index}`,
	}));
	const windows = Array.from({ length: windowCount }, (_, index) => ({
		id: `window-${index}`,
		name: `Window ${index}`,
		openings: Array.from({ length: openings }, (_, opening) => ({
			id: `opening-${index}-${opening}`,
			projectId: projects[opening].id,
		})),
	}));
	const applications = components.map((value) => ({
		packageId: value.packageId,
		componentId: value.componentId,
		choice: 'unconfigured' as const,
	}));
	const overrides = components.flatMap((component) =>
		component.scope === 'application'
			? []
			: projects.map((project) => ({
					packageId: component.packageId,
					componentId: component.componentId,
					projectId: project.id,
					choice: 'inherit' as const,
				})),
	);
	const prerequisites = components.flatMap((component) => {
		const ids = component.scope === 'application' ? [null] : projects.map((project) => project.id);
		return ids.map((projectId) => ({
			packageId: component.packageId,
			componentId: component.componentId,
			projectId,
			blockers: [],
		}));
	});
	const instances = components.flatMap((component) =>
		windows.flatMap((window) => {
			const targets =
				component.scope === 'application' ? [{ projectId: null, id: null }] : window.openings;
			return targets.map((opening) => ({
				packageId: component.packageId,
				componentId: component.componentId,
				projectId: opening.projectId,
				windowId: window.id,
				openingId: opening.id,
				status: 'inactive' as const,
				activationId: null,
				unavailableRequiredPublications: [],
				history: { blocked: false, setup: 'not-run' as const },
			}));
		}),
	);
	return {
		complete: true,
		source: { association: 'fixture-source', revision: 0 },
		catalog,
		artifacts: packages.map((value) => ({
			packageId: value.packageId,
			artifactId: `artifact-${value.packageId}`,
			version: value.version,
			fingerprint: 'a'.repeat(64),
		})),
		projects,
		windows,
		applications,
		overrides,
		prerequisites,
		instances,
		retryPolicy: 'automatic',
	};
}
function capture(value: unknown = fixture()): EnablementSnapshot {
	return captureEnablementSnapshot(value, caseId);
}
function assertCopiedFrozen(source: unknown, captured: unknown): void {
	if (captured !== null && typeof captured === 'object') {
		expect(captured).not.toBe(source);
		expect(Object.isFrozen(captured)).toBe(true);
		for (const key of Object.keys(captured)) {
			assertCopiedFrozen(record(source)[key], record(captured)[key]);
		}
	}
}
function reverseSets(input: EnablementSnapshot): void {
	for (const field of [
		'artifacts',
		'projects',
		'windows',
		'applications',
		'overrides',
		'prerequisites',
		'instances',
	]) {
		list(input, [field]).reverse();
	}
	for (const window of input.windows) {
		list(window, ['openings']).reverse();
	}
	for (const prerequisite of input.prerequisites) {
		list(prerequisite, ['blockers']).reverse();
	}
}

const recordPaths: Path[] = [
	[],
	['source'],
	['artifacts', 0],
	['projects', 0],
	['windows', 0],
	['windows', 0, 'openings', 0],
	['applications', 0],
	['overrides', 0],
	['prerequisites', 0],
	['instances', 0],
	['instances', 0, 'history'],
];
const arrayPaths: Path[] = [
	['artifacts'],
	['projects'],
	['windows'],
	['windows', 0, 'openings'],
	['applications'],
	['overrides'],
	['prerequisites'],
	['instances'],
];

describe('enablement snapshot capture', () => {
	it('captures explicit choices, unopened registrations and independent windows', () => {
		const result = capture();
		expect(result.applications[0].choice).toBe('unconfigured');
		expect(result.overrides).toHaveLength(2);
		expect(result.prerequisites).toHaveLength(3);
		expect(result.instances).toHaveLength(4);
		expect(result.instances.filter((value) => value.projectId === 'project-1')).toEqual([]);
	});
	it('requires an explicit publication list and rejects malformed publication entries without invoking accessors', () => {
		const malformed: unknown[] = [
			undefined,
			null,
			{},
			[{ alias: 'required' }],
			[{ activationId: 'activation' }],
			[{ alias: 'required', activationId: 'activation', extra: true }],
			[{ alias: '', activationId: 'activation' }],
			[{ alias: 'required', activationId: null }],
			[{ alias: 'a'.repeat(257), activationId: 'activation' }],
			[{ alias: 'required', activationId: 'é'.repeat(129) }],
			[{ alias: '\ud800', activationId: 'activation' }],
			Array.from({ length: 65 }, () => ({ alias: 'required', activationId: 'activation' })),
		];
		for (const publications of malformed) {
			const input = fixture();
			set(input, ['instances', 0, 'unavailableRequiredPublications'], publications);
			expect(() => capture(input)).toThrow();
		}
		const missing = fixture();
		delete record(missing.instances[0]).unavailableRequiredPublications;
		expect(() => capture(missing)).toThrow('unknown or missing field');
		let calls = 0;
		const getter = () => {
			calls++;
			return 'required';
		};
		for (const field of ['alias', 'activationId']) {
			const input = fixture();
			const publication = { alias: 'required', activationId: 'activation' };
			Object.defineProperty(publication, field, { get: getter });
			set(input, ['instances', 0, 'unavailableRequiredPublications'], [publication]);
			expect(() => capture(input)).toThrow('missing or accessor field');
		}
		for (const mode of ['sparse', 'accessor', 'extra']) {
			const input = fixture();
			const publications = [{ alias: 'required', activationId: 'activation' }];
			if (mode === 'sparse') {
				delete publications[0];
			} else if (mode === 'accessor') {
				Object.defineProperty(publications, '0', { get: getter });
			} else {
				record(publications).extra = true;
			}
			set(input, ['instances', 0, 'unavailableRequiredPublications'], publications);
			expect(() => capture(input)).toThrow();
		}
		expect(calls).toBe(0);
	});
	it('copies and freezes all nested input without freezing caller data', () => {
		const input = fixture();
		const result = capture(input);
		assertCopiedFrozen(input, result);
		expect(Object.isFrozen(input)).toBe(false);
		set(input, ['source', 'association'], 'changed');
		set(input, ['instances', 0, 'history', 'blocked'], true);
		set(input, ['catalog', 'packages', 0, 'version'], 'changed');
		expect(result.source.association).toBe('fixture-source');
		expect(result.instances[0].history.blocked).toBe(false);
		expect(result.catalog.packages[0].version).toBe('1.2.3-preview+exact');
	});
	it('normalizes all set-like lists but preserves the supplied catalog ordering', () => {
		const input = fixture(4, 8, 4, 2, 2);
		set(
			input,
			['prerequisites', 0, 'blockers'],
			['scope-review', 'permission', 'entry-unavailable'],
		);
		const expected = capture(input);
		reverseSets(input);
		expect(capture(input)).toEqual(expected);
		expect(expected.catalog).toEqual(input.catalog);
		expect(expected.applications.map(componentKey)).toEqual(
			expected.applications.map(componentKey).sort(),
		);
		expect(expected.prerequisites.map(contextKey)).toEqual(
			expected.prerequisites.map(contextKey).sort(),
		);
		expect(expected.instances.map(instanceKey)).toEqual(expected.instances.map(instanceKey).sort());
	});
	it('accepts exact bounds, including 16 project slots per window', () => {
		const result = capture(fixture(4, 8, 4, 2, 2, true));
		expect(result.instances).toHaveLength(32);
		expect(result.overrides).toHaveLength(32);
		expect(result.prerequisites).toHaveLength(32);
	});
	it('accepts no windows, no projects, and empty selected catalogs', () => {
		expect(capture(fixture(1, 2, 0, 0, 0)).instances).toEqual([]);
		expect(capture(fixture(0, 0, 0, 0, 0)).catalog.components).toEqual([]);
	});
	it.each(recordPaths)('requires exact fields at %j', (...path) => {
		const input = fixture();
		record(at(input, path)).extra = true;
		expect(() => capture(input)).toThrow();
		const missing = fixture();
		const row = record(at(missing, path));
		delete row[Object.keys(row)[0]];
		expect(() => capture(missing)).toThrow();
	});
	it('rejects getters, symbols, functions and non-plain records without invoking code', () => {
		let calls = 0;
		const getter = () => {
			calls++;
			return 'fixture-source';
		};
		for (const path of recordPaths) {
			const input = fixture();
			const row = record(at(input, path));
			Object.defineProperty(row, Object.keys(row)[0], { get: getter });
			expect(() => capture(input)).toThrow();
		}
		for (const value of [getter, new Date(), Object.create({}), new Map()]) {
			expect(() => capture(value)).toThrow();
		}
		const symbol = fixture();
		Object.defineProperty(symbol.source, Symbol('extra'), { value: true });
		expect(() => capture(symbol)).toThrow();
		const callback = fixture();
		set(callback, ['source', 'association'], getter);
		expect(() => capture(callback)).toThrow();
		expect(calls).toBe(0);
	});
	it('rejects sparse, accessor and extended arrays without reading array getters', () => {
		let calls = 0;
		for (const path of arrayPaths) {
			for (const mode of ['sparse', 'accessor', 'extra']) {
				const input = fixture();
				const values = list(input, path);
				if (mode === 'sparse') {
					delete values[0];
				} else if (mode === 'accessor') {
					Object.defineProperty(values, '0', {
						get: () => {
							calls++;
							return null;
						},
					});
				} else {
					record(values).extra = true;
				}
				expect(() => capture(input)).toThrow();
			}
		}
		expect(calls).toBe(0);
	});
	it('rejects duplicates and missing coverage in every required collection', () => {
		for (const path of arrayPaths) {
			const duplicate = fixture();
			const values = list(duplicate, path);
			values.push(structuredClone(values[0]));
			expect(() => capture(duplicate)).toThrow();
		}
		for (const field of ['artifacts', 'applications', 'overrides', 'prerequisites', 'instances']) {
			const input = fixture();
			list(input, [field]).pop();
			expect(() => capture(input)).toThrow();
		}
	});
	it('requires explicit overrides but accepts retained application rows without changing contexts', () => {
		const input = fixture();
		list(input, ['overrides']).push({
			packageId: 'package-0',
			componentId: 'component-0',
			projectId: 'project-0',
			choice: 'disabled',
		});
		const result = capture(input);
		expect(result.overrides).toHaveLength(3);
		expect(result.prerequisites).toHaveLength(3);
	});
	it('matches exact artifact provenance and distinct artifact identities', () => {
		for (const [path, value] of [
			[['artifacts', 0, 'version'], '1.2.3-preview+other'],
			[['artifacts', 0, 'fingerprint'], 'b'.repeat(64)],
			[['artifacts', 0, 'packageId'], 'unknown'],
			[['artifacts', 1, 'artifactId'], 'artifact-package-0'],
		] as [Path, unknown][]) {
			const input = fixture(2, 2);
			set(input, path, value);
			expect(() => capture(input)).toThrow();
		}
		expect(() => captureEnablementSnapshot(fixture(), 'wrong-case')).toThrow();
	});
	it('rejects stale and cross-scope references and wrong opening provenance', () => {
		const changes: [Path, unknown][] = [
			[['windows', 0, 'openings', 0, 'projectId'], 'unknown'],
			[['windows', 1, 'openings', 0, 'id'], 'opening-0-0'],
			[['applications', 0, 'componentId'], 'unknown'],
			[['overrides', 0, 'projectId'], 'unknown'],
			[['overrides', 0, 'componentId'], 'unknown'],
			[['prerequisites', 0, 'projectId'], 'project-0'],
			[['prerequisites', 1, 'projectId'], null],
			[['instances', 0, 'projectId'], 'project-0'],
			[['instances', 0, 'openingId'], 'opening-0-0'],
			[['instances', 2, 'projectId'], 'project-1'],
			[['instances', 2, 'openingId'], 'opening-1-0'],
			[['instances', 2, 'windowId'], 'unknown'],
		];
		for (const [path, value] of changes) {
			const input = fixture();
			set(input, path, value);
			expect(() => capture(input)).toThrow();
		}
		const repeated = fixture(1, 2, 2, 2, 2);
		set(repeated, ['windows', 0, 'openings', 1, 'projectId'], 'project-0');
		expect(() => capture(repeated)).toThrow();
	});
	it('validates completeness, revisions, strict booleans and enums', () => {
		const changes: [Path, unknown][] = [
			[['complete'], false],
			[['complete'], 1],
			[['source', 'revision'], -1],
			[['source', 'revision'], 0.5],
			[['source', 'revision'], NaN],
			[['source', 'revision'], Infinity],
			[['source', 'revision'], Number.MAX_SAFE_INTEGER + 1],
			[['source', 'revision'], '0'],
			[['applications', 0, 'choice'], 'inherit'],
			[['overrides', 0, 'choice'], 'unconfigured'],
			[['retryPolicy'], 'sometimes'],
			[['instances', 0, 'status'], 'blocked'],
			[['instances', 0, 'history', 'blocked'], 1],
			[['instances', 0, 'history', 'setup'], 'skipped'],
			[['prerequisites', 0, 'blockers'], ['native-unavailable']],
			[
				['prerequisites', 0, 'blockers'],
				['permission', 'permission'],
			],
		];
		for (const [path, value] of changes) {
			const input = fixture();
			set(input, path, value);
			expect(() => capture(input)).toThrow();
		}
		const safe = fixture();
		set(safe, ['source', 'revision'], Number.MAX_SAFE_INTEGER);
		expect(capture(safe).source.revision).toBe(Number.MAX_SAFE_INTEGER);
	});
	it('accepts only active observations with successful setup and nonnull activation identity', () => {
		for (const status of ['inactive', 'failed', 'active']) {
			for (const setup of ['not-run', 'failed', 'succeeded']) {
				for (const activationId of [null, 'activation-1']) {
					const input = fixture();
					set(input, ['instances', 0, 'status'], status);
					set(input, ['instances', 0, 'history', 'setup'], setup);
					set(input, ['instances', 0, 'activationId'], activationId);
					const valid =
						status === 'active'
							? setup === 'succeeded' && activationId !== null
							: activationId === null;
					if (valid) {
						expect(() => capture(input)).not.toThrow();
					} else {
						expect(() => capture(input)).toThrow();
					}
				}
			}
		}
	});
	it('enforces UTF-8 metadata limits and rejects empty and malformed text', () => {
		for (const [path, maximum] of [
			[['source', 'association'], 256],
			[['artifacts', 0, 'artifactId'], 256],
			[['projects', 0, 'name'], 1024],
			[['windows', 0, 'name'], 1024],
		] as [Path, number][]) {
			const input = fixture();
			set(input, path, 'é'.repeat(maximum / 2));
			expect(() => capture(input)).not.toThrow();
			for (const invalid of ['é'.repeat(maximum / 2) + 'a', '', ' ', '\ud800']) {
				set(input, path, invalid);
				expect(() => capture(input)).toThrow();
			}
		}
	});
	it('rejects each one-over-cap collection', () => {
		for (const input of [
			fixture(5, 5),
			fixture(4, 9),
			fixture(1, 2, 5),
			fixture(1, 2, 3, 3),
			fixture(1, 2, 3, 2, 3),
		]) {
			expect(() => capture(input)).toThrow();
		}
		for (const [path, cap] of [
			[['artifacts'], 4],
			[['applications'], 8],
			[['overrides'], 32],
			[['prerequisites'], 32],
			[['instances'], 32],
			[['prerequisites', 0, 'blockers'], 3],
		] as [Path, number][]) {
			const input = fixture();
			set(
				input,
				path,
				Array.from({ length: cap + 1 }, () => null),
			);
			expect(() => capture(input)).toThrow(/array limit/);
		}
	});
});

const component = { packageId: 'package-0', componentId: 'component-1' };
const retryTarget = {
	...component,
	projectId: 'project-0',
	windowId: 'window-0',
	openingId: 'opening-0-0',
};
describe('enablement request capture', () => {
	it.each([
		{ kind: 'recheck' },
		{ kind: 'application-choice', component, choice: 'enabled' },
		{
			kind: 'application-choice',
			component: { ...component, componentId: 'component-0' },
			choice: 'disabled',
		},
		{ kind: 'project-choice', component, projectId: 'project-1', choice: 'inherit' },
		{ kind: 'project-choice', component, projectId: 'project-0', choice: 'enabled' },
		{ kind: 'project-choice', component, projectId: 'project-0', choice: 'disabled' },
		{ kind: 'retry', instance: retryTarget },
		{
			kind: 'retry',
			instance: { ...retryTarget, componentId: 'component-0', projectId: null, openingId: null },
		},
	])('copies and freezes valid request %j', (input) => {
		const result = captureEnablementRequest(input, capture());
		expect(result).toEqual(input);
		assertCopiedFrozen(input, result);
	});
	it.each([
		{ kind: 'unknown' },
		{ kind: 'recheck', extra: true },
		{ kind: 'application-choice', component, choice: 'unconfigured' },
		{
			kind: 'application-choice',
			component: { ...component, componentId: 'missing' },
			choice: 'enabled',
		},
		{
			kind: 'application-choice',
			component: { ...component, callback: () => {} },
			choice: 'enabled',
		},
		{
			kind: 'project-choice',
			component: { ...component, componentId: 'component-0' },
			projectId: 'project-0',
			choice: 'enabled',
		},
		{ kind: 'project-choice', component, projectId: 'missing', choice: 'enabled' },
		{ kind: 'project-choice', component, projectId: 'project-0', choice: 'unconfigured' },
		{ kind: 'project-choice', component, choice: 'enabled' },
		{ kind: 'retry', instance: { ...retryTarget, openingId: 'old-opening' } },
		{ kind: 'retry', instance: { ...retryTarget, projectId: 'project-1' } },
		{ kind: 'retry', instance: { ...retryTarget, windowId: 'window-1' } },
		{ kind: 'retry', instance: { ...retryTarget, componentId: 'component-0' } },
		{ kind: 'retry', instance: { ...retryTarget, projectId: null, openingId: null } },
		{ kind: 'retry', instance: { ...retryTarget, activationId: 'extra' } },
		{ kind: 'retry' },
		null,
		() => {},
	])('rejects malformed or stale request %j', (input) => {
		expect(() => captureEnablementRequest(input, capture())).toThrow();
	});
	it('does not invoke accessors at any request depth', () => {
		let calls = 0;
		for (const path of [['kind'], ['component'], ['component', 'componentId']] as Path[]) {
			const input = { kind: 'application-choice', component: { ...component }, choice: 'enabled' };
			Object.defineProperty(at(input, path.slice(0, -1)), path[path.length - 1], {
				get: () => {
					calls++;
					return 'enabled';
				},
			});
			expect(() => captureEnablementRequest(input, capture())).toThrow();
		}
		const input = { kind: 'retry', instance: { ...retryTarget } };
		Object.defineProperty(input.instance, 'openingId', {
			get: () => {
				calls++;
				return retryTarget.openingId;
			},
		});
		expect(() => captureEnablementRequest(input, capture())).toThrow();
		expect(calls).toBe(0);
	});
});
