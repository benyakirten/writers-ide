import { describe, expect, it, vi } from 'vitest';
import { createBundledCatalog } from './bundled-catalog';
import { BundledSessionSource } from './bundled-session-source';
import {
	captureBundledPlanningSnapshot,
	type LiveWriteAdmission,
} from '../enablement/core/enablement-core';
import type { EnablementChoiceChange } from '../enablement/planner/model';
import {
	BUNDLED_WORD_PROCESSING_IDENTITY as provider,
	BUNDLED_BASIC_MENU_IDENTITY as consumer,
	BUNDLED_PROJECT_OUTLINE_IDENTITY as outline,
	BUNDLED_INSERT_ELEMENTS_IDENTITY as elements,
} from './bundled-identities';

function setup() {
	return new BundledSessionSource(createBundledCatalog().catalog);
}
function edit(
	component: EnablementChoiceChange['component'] = provider,
	before: 'enabled' | 'disabled' = 'enabled',
): EnablementChoiceChange {
	return {
		component,
		projectId: null,
		before,
		after: before === 'enabled' ? 'disabled' : 'enabled',
		reason: 'requested',
	};
}
async function saved(admission: LiveWriteAdmission): Promise<void> {
	expect(admission.accepted).toBe(true);
	if (admission.accepted) {
		expect(await admission.completion).toEqual({ status: 'saved-to-memory' });
	}
}

describe('bundled session source', () => {
	it('starts with frozen enabled intent, empty live facts and a fresh session association', () => {
		const { catalog } = createBundledCatalog();
		const source = new BundledSessionSource(catalog);
		const snapshot = source.read();
		expect(snapshot.catalog).toBe(catalog);
		expect(snapshot.provenance).toEqual({ kind: 'bundled', catalog });
		expect(snapshot.source.revision).toBe(0);
		expect(snapshot.source.association).not.toBe(
			new BundledSessionSource(catalog).read().source.association,
		);
		expect(snapshot.applications).toHaveLength(4);
		expect(snapshot.applications).toContainEqual({ ...outline, choice: 'enabled' });
		expect(snapshot.applications.every((row) => row.choice === 'enabled')).toBe(true);
		for (const key of ['windows', 'instances', 'projects', 'overrides'] as const) {
			expect(snapshot[key]).toEqual([]);
		}
		expect(Object.isFrozen(snapshot)).toBe(true);
		expect(Object.isFrozen(snapshot.applications[0])).toBe(true);
		expect(snapshot).not.toHaveProperty('artifacts');
		expect(source).not.toHaveProperty('nextWrite');
		expect(source).not.toHaveProperty('setPrerequisites');
	});

	it('applies a whole batch synchronously, advances once, then delivers immutable state', async () => {
		const source = setup();
		const owner = {};
		const before = source.read();
		const snapshots: (typeof before)[] = [];
		const listener = vi.fn(() => {
			snapshots.push(source.read());
		});
		source.subscribe(listener);
		await saved(
			source.admit(before.source, owner, [
				edit(provider),
				edit(consumer),
				edit(outline),
				edit(elements),
			]),
		);
		expect(listener).toHaveBeenCalledExactlyOnceWith({ owner, replaced: false });
		const [delivered] = snapshots;
		expect(delivered).toBe(source.read());
		expect(delivered.source.revision).toBe(1);
		expect(delivered.applications.every((row) => row.choice === 'disabled')).toBe(true);
		expect(delivered.catalog).toBe(before.catalog);
		expect(before.applications.every((row) => row.choice === 'enabled')).toBe(true);
	});

	it('does not write or notify for an empty Retry batch', async () => {
		const source = setup();
		const before = source.read();
		const listener = vi.fn();
		source.subscribe(listener);
		await saved(source.admit(before.source, {}));
		expect(source.read()).toBe(before);
		expect(listener).not.toHaveBeenCalled();
	});

	it.each([
		['wrong old choice', [edit(provider), edit(consumer, 'disabled')]],
		['duplicate', [edit(provider), edit(provider)]],
		[
			'excess batch',
			[edit(provider), edit(consumer), edit(outline), edit(elements), edit(provider)],
		],
		[
			'unknown identity',
			[edit(provider), { ...edit(consumer), component: { ...consumer, componentId: 'unknown' } }],
		],
		['project', [edit(provider), { ...edit(consumer), projectId: 'project' }]],
		['inherit', [edit(provider), { ...edit(consumer), after: 'inherit' }]],
		['unconfigured old choice', [edit(provider), { ...edit(consumer), before: 'unconfigured' }]],
		['invalid reason', [edit(provider), { ...edit(consumer), reason: 'other' }]],
		['extra fields', [edit(provider), { ...edit(consumer), policy: 'manual' }]],
	] as const)('refuses %s atomically', (_label, edits) => {
		const source = setup();
		const before = source.read();
		const listener = vi.fn();
		source.subscribe(listener);
		expect(source.admit(before.source, {}, edits as unknown as EnablementChoiceChange[])).toEqual({
			accepted: false,
		});
		expect(source.read()).toBe(before);
		expect(source.available).toBe(true);
		expect(listener).not.toHaveBeenCalled();
	});

	it('rejects stale, foreign and ABA stamps even when choices match again', async () => {
		const source = setup();
		const before = source.read();
		const foreign = setup().read();
		expect(source.admit(foreign.source, {}, [edit()])).toEqual({ accepted: false });
		await saved(source.admit(before.source, {}, [edit()]));
		expect(source.admit(before.source, {}, [edit(consumer)])).toEqual({ accepted: false });
		await saved(source.admit(source.read().source, {}, [edit(provider, 'disabled')]));
		expect(source.read().source.revision).toBe(2);
		expect(source.read().applications).toEqual(before.applications);
		expect(source.admit(before.source, {}, [edit()])).toEqual({ accepted: false });
	});

	it('refuses every policy setter and malformed stamp without mutation', () => {
		const source = setup();
		const before = source.read();
		for (const policy of ['automatic', 'manual'] as const) {
			expect(source.admit(before.source, {}, [], policy)).toEqual({ accepted: false });
		}
		for (const revision of [-1, NaN, Number.MAX_SAFE_INTEGER + 1]) {
			expect(source.admit({ ...before.source, revision }, {}, [edit()])).toEqual({
				accepted: false,
			});
		}
		expect(source.read()).toBe(before);
	});

	it('caps subscriptions and keeps stale disposal handles from releasing a later subscription', () => {
		const source = setup();
		const listener = vi.fn();
		const first = source.subscribe(listener);
		expect(() => source.subscribe(listener)).toThrow('subscriber');
		first();
		const second = source.subscribe(listener);
		first();
		expect(() => source.subscribe(listener)).toThrow('subscriber');
		second();
		expect(() => source.subscribe(listener)).not.toThrow();
	});

	it('closes admission before notifying, preserves state, and closes only once', () => {
		const source = setup();
		const before = source.read();
		const listener = vi.fn(() => {
			expect(source.available).toBe(false);
			expect(source.admit(before.source, {}, [edit()])).toEqual({ accepted: false });
		});
		source.subscribe(listener);
		source.close();
		source.close();
		expect(listener).toHaveBeenCalledExactlyOnceWith({ owner: null, replaced: true });
		expect(source.read()).toBe(before);
		expect(source.admit(before.source, {})).toEqual({ accepted: false });
		expect(() => source.subscribe(listener)).toThrow('unavailable');
	});

	it('does not misreport an accepted batch when a subscriber throws', async () => {
		const source = setup();
		source.subscribe(() => {
			throw new Error('observer failure');
		});
		await saved(source.admit(source.read().source, {}, [edit()]));
		expect(source.read().source.revision).toBe(1);
	});

	it('validates the safe-integer exhaustion boundary through core capture without a source seed seam', () => {
		const snapshot = setup().read();
		const maximum = {
			...snapshot,
			source: { ...snapshot.source, revision: Number.MAX_SAFE_INTEGER },
		};
		expect(captureBundledPlanningSnapshot(maximum).source.revision).toBe(Number.MAX_SAFE_INTEGER);
		expect(() =>
			captureBundledPlanningSnapshot({
				...maximum,
				source: { ...maximum.source, revision: Number.MAX_SAFE_INTEGER + 1 },
			}),
		).toThrow();
	});
});
