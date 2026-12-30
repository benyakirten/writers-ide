import { expect, test, type Page } from '@playwright/test';
import type { EnablementLiveSnapshot } from '../src/lib/plugins/enablement/live/enablement-live';
import type { EnablementPreview } from '../src/lib/plugins/enablement/planner/model';

async function json<T>(page: Page, id: string): Promise<T> {
	const text = await page.getByTestId(id).textContent();
	return JSON.parse(text!);
}
const snapshot = (page: Page) => json<EnablementLiveSnapshot>(page, 'snapshot');
const instance = (page: Page, windowId: string, project: string, component: string) =>
	page.getByTestId(`instance-${windowId}-${project}-${component}`);
async function review(page: Page, component: string, choice: string, scope = 'application') {
	await page.getByLabel('Component', { exact: true }).selectOption(component);
	await page.getByLabel('Choice scope', { exact: true }).selectOption(scope);
	await page.getByLabel('Choice', { exact: true }).selectOption(choice);
	await page.getByRole('button', { name: 'Review choice', exact: true }).click();
	await expect(page.getByRole('region', { name: 'Full impact review' })).toBeVisible();
	return json<EnablementPreview>(page, 'review');
}
async function confirm(page: Page) {
	await page.getByLabel('I confirm required-provider changes and cascade impact').check();
	await page.getByRole('button', { name: 'Confirm reviewed action' }).click();
	await expect(page.getByTestId('pending')).toHaveText('false');
	await expect(page.getByTestId('error')).toBeEmpty();
}
async function choose(page: Page, component: string, choice: string, scope = 'application') {
	const preview = await review(page, component, choice, scope);
	await confirm(page);
	return preview;
}
async function inspect(page: Page) {
	await page.getByRole('button', { name: 'Inspect source and optional APIs' }).click();
	return json<{
		optional: { activationId: string; value: string | null }[];
		adapters: { errors: number; registered: number }[];
		attempts: Record<string, number>;
	}>(page, 'probe');
}

test.beforeEach(async ({ page }) => {
	await page.goto('/');
	await expect(instance(page, 'w1', 'a', 'independent')).toHaveAttribute('data-status', 'active');
	await expect(instance(page, 'w2', 'a', 'independent')).toHaveAttribute('data-status', 'active');
});

test('reviews required closure and cross-window cascade, preserves optional activations and unopened choices', async ({
	page,
}) => {
	expect((await snapshot(page)).planningCurrent).toBe(true);
	await expect(page.getByTestId('planning-status')).toContainText('current validated capture');
	await choose(page, 'optional', 'enabled');
	const absent = await inspect(page);
	expect(absent.optional).toHaveLength(3);
	expect(absent.optional.every((row) => row.value === null)).toBe(true);
	const preview = await review(page, 'consumer', 'enabled');
	expect(preview.requiresConsent).toBe(true);
	expect(
		preview.changes.some(
			(row) => row.component.componentId === 'provider' && row.reason === 'required-provider',
		),
	).toBe(true);
	expect(preview.starts.some((row) => row.windowId === 'w1' && row.projectId === 'b')).toBe(true);
	await page.getByRole('button', { name: 'Confirm reviewed action' }).click();
	await expect(page.getByTestId('error')).toContainText('Consent');
	await expect(instance(page, 'w1', 'app', 'provider')).toHaveAttribute('data-status', 'inactive');
	await confirm(page);
	const available = await inspect(page);
	expect(available.optional.map((row) => row.activationId)).toEqual(
		absent.optional.map((row) => row.activationId),
	);
	expect(available.optional.every((row) => row.value !== null)).toBe(true);
	const cascade = await review(page, 'provider', 'disabled');
	expect(cascade.stops.filter((row) => row.componentId === 'consumer')).toHaveLength(3);
	await confirm(page);
	await expect(instance(page, 'w1', 'b', 'consumer')).toHaveAttribute('data-status', 'inactive');
	const disabled = await inspect(page);
	expect(disabled.optional.map((row) => row.activationId)).toEqual(
		absent.optional.map((row) => row.activationId),
	);
	expect(disabled.optional.every((row) => row.value === null)).toBe(true);
	const stopped = await snapshot(page);
	expect(stopped.planning.applications.find((row) => row.componentId === 'consumer')!.choice).toBe(
		'enabled',
	);
	await choose(page, 'provider', 'enabled');
	await expect(instance(page, 'w1', 'a', 'consumer')).toHaveAttribute('data-status', 'active');
	await expect(instance(page, 'w1', 'b', 'consumer')).toHaveAttribute('data-status', 'active');
	await expect(instance(page, 'w2', 'a', 'consumer')).toHaveAttribute('data-status', 'active');
	const restored = await inspect(page);
	expect(restored.optional.map((row) => row.activationId)).toEqual(
		absent.optional.map((row) => row.activationId),
	);
	expect(restored.optional.every((row) => row.value !== null)).toBe(true);
	await choose(page, 'consumer', 'disabled', 'unopened');
	expect(
		(await snapshot(page)).planning.overrides.find(
			(row) => row.componentId === 'consumer' && row.projectId === 'unopened',
		)!.choice,
	).toBe('disabled');
	await choose(page, 'consumer', 'enabled', 'unopened');
	await choose(page, 'consumer', 'inherit', 'unopened');
	expect(
		(await snapshot(page)).planning.instances.some((row) => row.projectId === 'unopened'),
	).toBe(false);
});

test('memory success survives setup failure; exact Retry repairs only its required window closure', async ({
	page,
}) => {
	await page.getByLabel('Fail provider setup', { exact: true }).check();
	await choose(page, 'consumer', 'enabled');
	const failed = await snapshot(page);
	expect(failed.result!.write).toBe('saved-to-memory');
	expect(failed.result!.instances.some((row) => row.outcome === 'setup-failed')).toBe(true);
	expect(
		failed.result!.instances.some(
			(row) => row.componentId === 'consumer' && row.outcome === 'blocked',
		),
	).toBe(true);
	expect(
		failed.planning.instances
			.filter((row) => row.componentId === 'consumer')
			.every((row) => row.history.setup === 'not-run'),
	).toBe(true);
	expect((await inspect(page)).attempts.provider).toBe(2);
	await page.getByLabel('Fail provider setup', { exact: true }).uncheck();
	await page.getByRole('button', { name: 'Policy Automatic', exact: true }).click();
	await expect(page.getByTestId('pending')).toHaveText('false');
	expect((await inspect(page)).attempts.provider).toBe(2);
	await page.getByRole('button', { name: 'Retry w1 a consumer', exact: true }).click();
	const retry = await json<EnablementPreview>(page, 'review');
	expect(retry.starts.every((row) => row.windowId === 'w1')).toBe(true);
	await confirm(page);
	await expect(instance(page, 'w1', 'a', 'consumer')).toHaveAttribute('data-status', 'active');
	await expect(instance(page, 'w2', 'app', 'provider')).toHaveAttribute('data-status', 'failed');
	await expect(instance(page, 'w2', 'a', 'consumer')).toHaveAttribute('data-status', 'inactive');
	expect((await snapshot(page)).result!.write).toBe('not-needed');
});

test('real workspace placements and activation-independent content, formatting and undo survive toggles', async ({
	page,
}) => {
	const editor = page
		.getByRole('region', { name: 'Logical workspace w1', exact: true })
		.getByRole('textbox');
	const before = await instance(page, 'w2', 'a', 'independent').getAttribute('data-activation');
	const unrelated = await instance(page, 'w1', 'b', 'independent').getAttribute('data-activation');
	const placement = page.getByTestId('placement-w1-a-view');
	const placementId = await placement.getAttribute('data-placement');
	await editor.click();
	await page.keyboard.press('ControlOrMeta+End');
	await page.keyboard.type(' alpha');
	await expect(editor).toHaveText('Manuscript alpha');
	for (let index = 0; index < 5; index++) {
		await page.keyboard.press('ArrowLeft');
	}
	for (let index = 0; index < 5; index++) {
		await page.keyboard.press('Shift+ArrowRight');
	}
	await expect.poll(() => page.evaluate(() => window.getSelection()?.toString())).toBe('alpha');
	// Native selectionchange reaches ProseMirror asynchronously in Chromium.
	await expect(editor).toHaveAttribute('data-selection-text', 'alpha');
	await expect(editor).toHaveAttribute('data-selection-forward', 'true');
	await page.keyboard.press('ControlOrMeta+b');
	await expect(editor.locator('strong')).toHaveText('alpha');
	await choose(page, 'independent', 'disabled', 'a');
	await expect(placement).toHaveAttribute('data-registered', 'false');
	await expect(placement).toHaveAttribute('data-placement', placementId!);
	await expect(page.getByTestId('placement-w1-a-toolbar')).toHaveAttribute('data-cost', '1');
	await choose(page, 'independent', 'enabled', 'a');
	await expect(editor.locator('strong')).toHaveText('alpha');
	await expect(instance(page, 'w1', 'b', 'independent')).toHaveAttribute(
		'data-activation',
		unrelated!,
	);
	await expect(placement).toHaveAttribute('data-placement', placementId!);
	// Project-local edits affect a in both windows. The unrelated b activation stays healthy.
	await choose(page, 'consumer', 'enabled');
	const healthy = await instance(page, 'w2', 'a', 'independent').getAttribute('data-activation');
	expect(healthy).not.toBe(before);
	await choose(page, 'provider', 'disabled');
	await expect(instance(page, 'w2', 'a', 'independent')).toHaveAttribute(
		'data-activation',
		healthy!,
	);
	await page.getByRole('button', { name: 'Select w1 b', exact: true }).click();
	await expect(placement).toHaveAttribute('data-visible', 'false');
	await page.getByRole('button', { name: 'Select w1 a', exact: true }).click();
	await expect(editor.locator('strong')).toHaveText('alpha');
	await editor.click();
	await page.keyboard.press('ControlOrMeta+z');
	await expect(editor.locator('strong')).toHaveCount(0);
	await expect(editor).toHaveText('Manuscript alpha');
	await page.keyboard.press('ControlOrMeta+z');
	await expect(editor).toHaveText('Manuscript');
	const probes = await inspect(page);
	expect(
		probes.adapters.every(
			(row) => row.errors === 0 && row.registered === (row === probes.adapters[0] ? 7 : 4),
		),
	).toBe(true);
});

test('delayed execution and delivery separate saved intent from applied state; Manual still stops unsafe instances', async ({
	page,
}) => {
	await choose(page, 'consumer', 'enabled');
	await page.getByRole('button', { name: 'Policy Manual', exact: true }).click();
	await expect(page.getByTestId('policy')).toHaveText('manual');
	await page.getByRole('button', { name: 'Hold next execution and delivery', exact: true }).click();
	await review(page, 'optional', 'enabled');
	await page.getByLabel('I confirm required-provider changes and cascade impact').check();
	await page.getByRole('button', { name: 'Confirm reviewed action' }).click();
	await expect(page.getByTestId('pending')).toHaveText('true');
	await page.getByRole('button', { name: 'Inspect source and optional APIs' }).click();
	const before = await json<{ applications: { componentId: string; choice: string }[] }>(
		page,
		'saved',
	);
	expect(before.applications.find((row) => row.componentId === 'optional')!.choice).toBe(
		'disabled',
	);
	await page.getByRole('button', { name: 'Release execution', exact: true }).click();
	await expect
		.poll(async () => {
			await page.getByRole('button', { name: 'Inspect source and optional APIs' }).click();
			const saved = await json<typeof before>(page, 'saved');
			return saved.applications.find((row) => row.componentId === 'optional')!.choice;
		})
		.toBe('enabled');
	await expect(instance(page, 'w1', 'a', 'optional')).toHaveAttribute('data-status', 'inactive');
	await expect(page.getByTestId('pending')).toHaveText('true');
	await page.getByLabel('Block provider permission', { exact: true }).check();
	await expect(instance(page, 'w1', 'app', 'provider')).toHaveAttribute('data-status', 'inactive');
	await expect(instance(page, 'w1', 'a', 'consumer')).toHaveAttribute('data-status', 'inactive');
	await page.getByLabel('Block provider permission', { exact: true }).uncheck();
	await page.getByRole('button', { name: 'Release delivery', exact: true }).click();
	await expect(page.getByTestId('pending')).toHaveText('false');
	expect((await snapshot(page)).result!.write).toBe('saved-to-memory');
	await expect(instance(page, 'w1', 'app', 'provider')).toHaveAttribute('data-status', 'inactive');
	await page.getByRole('button', { name: 'Policy Automatic', exact: true }).click();
	await expect(page.getByTestId('policy')).toHaveText('automatic');
	await expect(instance(page, 'w1', 'a', 'consumer')).toHaveAttribute('data-status', 'active');
});
