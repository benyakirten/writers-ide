import { afterEach, expect, it, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import BundledPluginManager from './BundledPluginManager.svelte';
import {
	BundledEnablementPlanner,
	captureBundledPlanningCatalog,
	captureBundledPlanningSnapshot,
	type EnablementLiveResult,
	type EnablementPreview,
	type PlanningCatalog,
} from '../enablement/core/enablement-core';
import type { BundledManagementSnapshot, BundledPluginManagement } from './bundled-management';

const provider = { packageId: '@writers-ide/word-processing', componentId: 'editor' };
const menu = { packageId: '@writers-ide/basic-menu', componentId: 'toolbar' };
const api = { id: 'writers-ide.word-processing', major: 1 };
const mounted: ReturnType<typeof mount>[] = [];
afterEach(async () => {
	for (const component of mounted.splice(0)) {
		await unmount(component);
	}
	document.body.replaceChildren();
});

function initial(): BundledManagementSnapshot {
	const components: PlanningCatalog['components'] = [provider, menu].map((identity, index) => ({
		...identity,
		displayName: index === 0 ? 'Editor integration' : 'Basic Menu',
		description: 'Bundled writing feature.',
		scope: 'application',
		entry: identity.componentId,
		styles: [],
		runtimeProfile: 'bundled',
		defaultEnabled: true,
		capabilities: index === 0 ? [] : ['contributions.toolbar'],
		permissions: [],
		provides: index === 0 ? [api] : [],
		commands: [],
		dependencies:
			index === 0
				? []
				: [
						{
							alias: 'editor',
							provider,
							version: '>=0.1.0 <1.0.0',
							optional: false,
							binding: 'instance',
							apis: [api],
							commands: [],
						},
					],
	}));
	const catalog = captureBundledPlanningCatalog({
		supportedProfiles: ['bundled'],
		packages: components.map((component) => ({
			packageId: component.packageId,
			version: '0.1.0',
			displayName: component.displayName,
			description: component.description,
		})),
		components,
		resolution: {
			components: components.map((component) => ({
				...componentIdentity(component),
				blockers: [],
				dependencies: component.dependencies.map(({ alias }) => ({
					alias,
					binding: 'same-window',
					issues: [],
				})),
			})),
			requiredOrder: [provider, menu],
			requiredCycles: [],
		},
	});
	const planning = captureBundledPlanningSnapshot({
		complete: true,
		source: { association: 'session', revision: 0 },
		catalog,
		provenance: { kind: 'bundled', catalog },
		projects: [],
		overrides: [],
		windows: [{ id: 'window', name: 'Workspace', openings: [] }],
		applications: [provider, menu].map((identity) => ({ ...identity, choice: 'enabled' })),
		prerequisites: [provider, menu].map((identity) => ({
			...identity,
			projectId: null,
			blockers: [],
		})),
		instances: [provider, menu].map((identity, index) => ({
			...identity,
			projectId: null,
			windowId: 'window',
			openingId: null,
			status: 'active',
			activationId: `activation-${index}`,
			unavailableRequiredPublications: [],
			history: { blocked: false, setup: 'succeeded' },
		})),
		retryPolicy: 'automatic',
	});
	return {
		planning,
		planningCurrent: true,
		pending: false,
		unavailable: false,
		closed: false,
		result: null,
		adapterErrors: [],
	};
}
function componentIdentity(value: typeof provider) {
	return { packageId: value.packageId, componentId: value.componentId };
}

function setup(value = initial()) {
	let current = value;
	let listener: ((snapshot: BundledManagementSnapshot) => void) | undefined;
	let held: EnablementPreview | null = null;
	const dispose = vi.fn(() => {
		listener = undefined;
	});
	const management: BundledPluginManagement = {
		snapshot: vi.fn(() => current),
		subscribe: vi.fn((callback) => {
			listener = callback;
			return dispose;
		}),
		review: vi.fn((request) => {
			held = new BundledEnablementPlanner(current.planning).preview(request);
			return held;
		}),
		confirm: vi.fn(async (preview: EnablementPreview): Promise<EnablementLiveResult> => {
			expect(preview).toBe(held);
			return { write: 'not-needed', instances: [] };
		}),
		cancelReview: vi.fn(() => {
			held = null;
		}),
	};
	function render() {
		const target = document.createElement('div');
		document.body.append(target);
		const component = mount(BundledPluginManager, { target, props: { management } });
		mounted.push(component);
		flushSync();
		return { target, component };
	}
	function publish(snapshot: BundledManagementSnapshot) {
		current = snapshot;
		listener?.(snapshot);
		flushSync();
	}
	return { management, render, publish, dispose };
}
function button(target: HTMLElement, text: string): HTMLButtonElement {
	const buttons = Array.from(target.querySelectorAll('button'));
	const found = buttons.find((element) => element.textContent?.trim() === text);
	expect(found, text).toBeDefined();
	return found!;
}
async function click(target: HTMLElement, text: string) {
	button(target, text).click();
	flushSync();
	await tick();
	flushSync();
}

it('subscribes once, keeps intent separate from runtime, and cancels a review on unmount', async () => {
	const fixture = setup();
	const { target, component } = fixture.render();
	expect(fixture.management.subscribe).toHaveBeenCalledTimes(1);
	expect(autoConfirmCheckbox(target).checked).toBe(false);
	expect(target.textContent).toContain(
		'Plugin choices apply only to this session. Reloading restores the defaults.',
	);
	expect(
		Array.from(target.querySelectorAll('[role="status"]'), (element) => element.textContent),
	).toEqual(['Active', 'Active']);
	await click(target, 'Disable Basic Menu');
	expect(fixture.management.confirm).not.toHaveBeenCalled();
	expect(button(target, 'Cancel')).toBe(document.activeElement);
	await unmount(component);
	mounted.splice(mounted.indexOf(component), 1);
	expect(fixture.dispose).toHaveBeenCalledTimes(1);
	expect(fixture.management.cancelReview).toHaveBeenCalledTimes(1);
});

function autoConfirmCheckbox(target: HTMLElement): HTMLInputElement {
	return target.querySelector<HTMLInputElement>('input[name="auto-confirm-routine-changes"]')!;
}

function enableAutoConfirm(target: HTMLElement): void {
	autoConfirmCheckbox(target).click();
	flushSync();
}

it('requires explicit cascade consent even with auto-confirm and never replaces the held review for status updates', async () => {
	const fixture = setup();
	const { target } = fixture.render();
	enableAutoConfirm(target);
	await click(target, 'Disable Editor integration');
	expect(target.textContent).toContain('Basic Menu');
	expect(fixture.management.confirm).not.toHaveBeenCalled();
	expect(button(target, 'Confirm change').disabled).toBe(true);
	expect(autoConfirmCheckbox(target).disabled).toBe(true);
	fixture.publish({
		...initial(),
		adapterErrors: [{ placementId: 'qualified-placement', message: 'Adapter failed' }],
	});
	expect(fixture.management.review).toHaveBeenCalledTimes(1);
	expect(target.textContent).toContain('Presentation adapter errors');
	const consent = target.querySelector<HTMLInputElement>('[role="group"] input[type="checkbox"]')!;
	consent.click();
	flushSync();
	await click(target, 'Confirm change');
	expect(fixture.management.confirm).toHaveBeenCalledWith(expect.anything(), { consent: true });
});

it('refuses a stale review without automatically reviewing or confirming a replacement', async () => {
	const fixture = setup();
	vi.mocked(fixture.management.confirm).mockRejectedValueOnce(new Error('Stale review'));
	const { target } = fixture.render();
	await click(target, 'Disable Basic Menu');
	await click(target, 'Confirm change');
	expect(target.textContent).toContain('Stale review');
	expect(target.textContent).toContain('Request a fresh review');
	expect(fixture.management.review).toHaveBeenCalledTimes(1);
	expect(fixture.management.confirm).toHaveBeenCalledTimes(1);
	expect(target.querySelector('[role="group"]')).toBeNull();
	await click(target, 'Disable Basic Menu');
	expect(fixture.management.review).toHaveBeenCalledTimes(2);
	expect(fixture.management.confirm).toHaveBeenCalledTimes(1);
});

it('keeps an admitted action owned after close and renders the owner result on reopen', async () => {
	const fixture = setup();
	let finish!: (result: EnablementLiveResult) => void;
	vi.mocked(fixture.management.confirm).mockImplementation(
		() =>
			new Promise((resolve) => {
				finish = resolve;
			}),
	);
	const first = fixture.render();
	await click(first.target, 'Disable Basic Menu');
	await click(first.target, 'Confirm change');
	expect(button(first.target, 'Disable Editor integration').disabled).toBe(true);
	await unmount(first.component);
	mounted.splice(mounted.indexOf(first.component), 1);
	expect(fixture.management.cancelReview).not.toHaveBeenCalled();
	const result: EnablementLiveResult = {
		write: 'saved-to-memory',
		instances: [
			{ ...menu, projectId: null, windowId: 'window', openingId: null, outcome: 'setup-failed' },
		],
	};
	fixture.publish({ ...initial(), result });
	finish(result);
	await tick();
	const second = fixture.render();
	expect(second.target.textContent).toContain('Choice result: Updated for this session');
	expect(second.target.textContent).toContain('Runtime: setup-failed');
});

it('shows setup failure with Enabled intent and reviews the exact Retry instance', async () => {
	const snapshot = initial();
	const instances = snapshot.planning.instances.map((instance) =>
		instance.packageId === menu.packageId
			? {
					...instance,
					status: 'failed' as const,
					activationId: null,
					history: { blocked: false, setup: 'failed' as const },
				}
			: instance,
	);
	const fixture = setup({
		...snapshot,
		planning: captureBundledPlanningSnapshot({ ...snapshot.planning, instances }),
	});
	const { target } = fixture.render();
	expect(target.textContent).toContain('Enabled');
	expect(target.textContent).toContain('Setup failed');
	await click(target, 'Retry Basic Menu');
	expect(fixture.management.review).toHaveBeenCalledWith({
		kind: 'retry',
		instance: { ...menu, projectId: null, windowId: 'window', openingId: null },
	});
	expect(fixture.management.confirm).not.toHaveBeenCalled();
});

it('shows preserved Enabled menu intent as Blocked when its provider is Disabled', () => {
	const snapshot = initial();
	const applications = snapshot.planning.applications.map((row) =>
		row.packageId === provider.packageId ? { ...row, choice: 'disabled' as const } : row,
	);
	const instances = snapshot.planning.instances.map((row) => ({
		...row,
		status: 'inactive' as const,
		activationId: null,
	}));
	const fixture = setup({
		...snapshot,
		planning: captureBundledPlanningSnapshot({ ...snapshot.planning, applications, instances }),
	});
	const { target } = fixture.render();
	const articles = target.querySelectorAll('article');
	expect(articles[0].textContent).toContain('Disabled');
	expect(articles[0].querySelector('[role="status"]')?.textContent).toBe('Inactive');
	expect(articles[1].textContent).toContain('Enabled');
	expect(articles[1].querySelector('[role="status"]')?.textContent).toBe('Blocked');
	expect(articles[1].textContent).toContain('Required provider unavailable: Editor integration');
	expect(fixture.management.review).not.toHaveBeenCalled();
});

it('describes enabling a required provider accurately and requires explicit consent', async () => {
	const snapshot = initial();
	const applications = snapshot.planning.applications.map((row) => ({
		...row,
		choice: 'disabled' as const,
	}));
	const instances = snapshot.planning.instances.map((row) => ({
		...row,
		status: 'inactive' as const,
		activationId: null,
	}));
	const fixture = setup({
		...snapshot,
		planning: captureBundledPlanningSnapshot({ ...snapshot.planning, applications, instances }),
	});
	const { target } = fixture.render();
	enableAutoConfirm(target);
	await click(target, 'Enable Basic Menu');
	expect(fixture.management.confirm).not.toHaveBeenCalled();
	expect(target.textContent).toContain('I consent to enabling the listed required providers.');
	expect(target.textContent).not.toContain('I consent to stopping');
	expect(button(target, 'Confirm change').disabled).toBe(true);
	const consent = target.querySelector<HTMLInputElement>('[role="group"] input[type="checkbox"]')!;
	consent.click();
	flushSync();
	await click(target, 'Confirm change');
	expect(fixture.management.confirm).toHaveBeenCalledWith(expect.anything(), { consent: true });
});

it.each(['Disable Basic Menu', 'Retry Basic Menu'])(
	'auto-confirms a fresh routine %s action without dependency consent',
	async (action) => {
		const snapshot = initial();
		const instances = snapshot.planning.instances.map((instance) =>
			action === 'Retry Basic Menu' && instance.packageId === menu.packageId
				? {
						...instance,
						status: 'failed' as const,
						activationId: null,
						history: { blocked: false, setup: 'failed' as const },
					}
				: instance,
		);
		const fixture = setup({
			...snapshot,
			planning: captureBundledPlanningSnapshot({ ...snapshot.planning, instances }),
		});
		const { target } = fixture.render();
		enableAutoConfirm(target);
		await click(target, action);
		expect(fixture.management.review).toHaveBeenCalledTimes(1);
		expect(fixture.management.confirm).toHaveBeenCalledTimes(1);
		expect(fixture.management.confirm).toHaveBeenCalledWith(expect.anything(), { consent: false });
		expect(target.querySelector('[role="group"]')).toBeNull();
		expect(button(target, action)).toBe(document.activeElement);
	},
);

it('turning auto-confirm off restores the routine review step', async () => {
	const fixture = setup();
	const { target } = fixture.render();
	enableAutoConfirm(target);
	autoConfirmCheckbox(target).click();
	flushSync();
	await click(target, 'Disable Basic Menu');
	expect(fixture.management.confirm).not.toHaveBeenCalled();
	expect(button(target, 'Confirm change')).toBeDefined();
});

it.each(['stale', 'refused'])(
	'reports an auto-confirm %s failure without replay',
	async (outcome) => {
		const fixture = setup();
		if (outcome === 'stale') {
			vi.mocked(fixture.management.confirm).mockRejectedValueOnce(new Error('Stale review'));
		} else {
			vi.mocked(fixture.management.confirm).mockResolvedValueOnce({
				write: 'refused',
				instances: [],
			});
		}
		const { target } = fixture.render();
		enableAutoConfirm(target);
		await click(target, 'Disable Basic Menu');
		expect(target.textContent).toContain(outcome === 'stale' ? 'Stale review' : 'Action refused');
		expect(fixture.management.review).toHaveBeenCalledTimes(1);
		expect(fixture.management.confirm).toHaveBeenCalledTimes(1);
		expect(target.querySelector('[role="group"]')).toBeNull();
		expect(target.textContent).not.toContain('Updated for this session');
	},
);

it('reports a refused result without replacing the review or claiming choice application', async () => {
	const fixture = setup();
	vi.mocked(fixture.management.confirm).mockResolvedValueOnce({ write: 'refused', instances: [] });
	const { target } = fixture.render();
	await click(target, 'Disable Basic Menu');
	await click(target, 'Confirm change');
	expect(target.textContent).toContain('Action refused');
	expect(target.textContent).not.toContain('Updated for this session');
	expect(fixture.management.review).toHaveBeenCalledTimes(1);
	expect(fixture.management.confirm).toHaveBeenCalledTimes(1);
});
