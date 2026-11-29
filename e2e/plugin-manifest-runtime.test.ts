import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/manifest-runtime/runtime';

async function summary(page: Page) {
	return page.evaluate(() => window.manifestFixture.summary());
}

async function commandFailure(page: Page, lease: string) {
	return page.evaluate(async (name) => {
		try {
			await window.manifestFixture.leaseExecute(name, 'must not execute');
			return 'unexpected-success';
		} catch (error) {
			return (error as { code?: string }).code ?? 'unclassified-error';
		}
	}, lease);
}

test('generated manifest admission, window/opening routing and final cleanup in two real pages', async ({
	context,
}) => {
	const first = await context.newPage();
	const second = await context.newPage();
	const pageErrors: string[] = [];
	for (const page of [first, second]) {
		page.on('pageerror', (error) => pageErrors.push(error.message));
	}
	await Promise.all([first.goto('/'), second.goto('/?disabled-second')]);
	for (const page of [first, second]) {
		await expect(
			page.getByRole('heading', { name: 'Manifest runtime application assembly' }),
		).toBeVisible();
		const initial = await summary(page);
		expect(initial).toMatchObject({
			caseId: 'manifest-runtime-v1',
			packages: 4,
			definitions: 8,
			callbacks: {},
		});
	}

	const openings = await Promise.all(
		[first, second].map((page) =>
			page.evaluate(() => {
				const fixture = window.manifestFixture;
				const one = fixture.open('first');
				const two = fixture.open('second');
				fixture.select('first');
				fixture.activate('consumers', 'panel', null);
				fixture.connect('first', 'first');
				fixture.watch('first');
				return [one, two];
			}),
		),
	);
	for (const page of [first, second]) {
		expect(await page.evaluate(() => window.manifestFixture.leaseRead('first'))).toBeNull();
		expect(await commandFailure(page, 'first')).toBe('unavailable');
		expect((await summary(page)).callbacks).toEqual({ 'consumers/panel:application': 1 });
	}

	// Activating a consumer starts its whole required closure, including the
	// lifecycle-only global dependency, but only in this browser page.
	await first.evaluate(() => window.manifestFixture.activate('consumers', 'consumer', 'first'));
	const started = await summary(first);
	expect(started.events).toEqual([
		'activate:consumers/panel:application',
		'activate:services/editor:first',
		'activate:services/global:application',
		'activate:consumers/consumer:first',
	]);
	expect(started.availability).toEqual([false, true]);
	expect(await first.evaluate(() => window.manifestFixture.read('first'))).toBe(
		openings[0][0].openingId,
	);
	expect(await first.evaluate(() => window.manifestFixture.leaseRead('first'))).toBe(
		openings[0][0].openingId,
	);
	expect(
		await first.evaluate(() => window.manifestFixture.execute('first', 'page-one/direct')),
	).toBe('page-one/direct');
	expect(
		await first.evaluate(() => window.manifestFixture.leaseExecute('first', 'page-one/lease')),
	).toBe('page-one/lease');
	expect((await summary(second)).callbacks).toEqual({ 'consumers/panel:application': 1 });
	expect(await second.evaluate(() => window.manifestFixture.leaseRead('first'))).toBeNull();

	await second.evaluate(() => window.manifestFixture.activate('consumers', 'consumer', 'first'));
	expect(await second.evaluate(() => window.manifestFixture.read('first'))).toBe(
		openings[1][0].openingId,
	);
	expect(
		await second.evaluate(() => window.manifestFixture.execute('first', 'page-two/direct')),
	).toBe('page-two/direct');
	for (const page of [first, second]) {
		// A matching, active global API cannot satisfy this incompatible version edge.
		expect(await page.evaluate(() => window.manifestFixture.wrongVersion())).toBeNull();
		expect(await page.evaluate(() => window.manifestFixture.probeUnavailableRoutes())).toEqual({
			rootSelected: true,
			leaseInstance: true,
			wrongScope: true,
			selectedApplication: true,
			missing: true,
		});
		const current = await summary(page);
		expect(
			current.contexts.every(
				(ctx) => ctx.native.projectFiles === null && ctx.native.externalLinks === null,
			),
		).toBe(true);
	}

	await first.evaluate(() => {
		const fixture = window.manifestFixture;
		fixture.activate('consumers', 'consumer', 'second');
		fixture.connect('second', 'second');
		fixture.select('second');
	});
	expect(await first.evaluate(() => window.manifestFixture.leaseRead('first'))).toBe(
		openings[0][0].openingId,
	);
	expect(await first.evaluate(() => window.manifestFixture.leaseRead('second'))).toBe(
		openings[0][1].openingId,
	);
	const afterSelection = await summary(first);
	const firstProjectContexts = afterSelection.contexts.filter((ctx) => ctx.project?.id === 'first');
	expect(firstProjectContexts.every((ctx) => !ctx.aborted)).toBe(true);

	// A denied required provider blocks its consumer before either callback runs.
	const denied = await second.evaluate(() => {
		const fixture = window.manifestFixture;
		const rejections: string[] = [];
		function deniedActivation(pkg: string, component: string) {
			try {
				fixture.activate(pkg, component, 'second');
			} catch (error) {
				rejections.push(error instanceof Error ? error.message : String(error));
			}
			const row = fixture
				.summary()
				.rows.find(
					(row) =>
						row.packageId === `@fixture/${pkg}` &&
						row.componentId === component &&
						row.project?.id === 'second',
				);
			if (!row) {
				throw new Error(`Missing blocked metadata: ${pkg}/${component}`);
			}
			return row;
		}
		const consumer = deniedActivation('consumers', 'consumer');
		fixture.connect('second', 'second');
		fixture.select('second');
		const blocked = [
			deniedActivation('blocked', 'unsupported'),
			deniedActivation('blocked', 'restricted'),
			deniedActivation('extras', 'styled'),
		];
		fixture.activate('extras', 'healthy', 'second');
		return { consumer, blocked, rejections, summary: fixture.summary() };
	});
	expect(denied.rejections).toHaveLength(4);
	for (const message of denied.rejections) {
		expect(message).toContain('Component is not admitted:');
	}
	expect(denied.consumer.admission).toBe('blocked');
	expect(denied.consumer.runtime).toBeNull();
	expect(denied.consumer.blockers.length).toBeGreaterThan(0);
	for (const row of denied.blocked) {
		expect(row.admission).toBe('blocked');
		expect(row.runtime).toBeNull();
		expect(row.blockers.length).toBeGreaterThan(0);
	}
	expect(denied.blocked[0].staticBlockers.length).toBeGreaterThan(0);
	expect(denied.blocked[1].staticBlockers).toEqual([]);
	expect(denied.blocked[2].staticBlockers).toEqual([]);
	for (const key of [
		'services/editor:second',
		'consumers/consumer:second',
		'blocked/unsupported:second',
		'blocked/restricted:second',
		'extras/styled:second',
	]) {
		expect(denied.summary.callbacks[key] ?? 0).toBe(0);
	}
	expect(denied.summary.callbacks['extras/healthy:second']).toBe(1);
	expect(await second.evaluate(() => window.manifestFixture.leaseRead('second'))).toBeNull();
	expect(await commandFailure(second, 'second')).toBe('unavailable');
	expect(await second.evaluate(() => window.manifestFixture.leaseRead('first'))).toBe(
		openings[1][0].openingId,
	);

	// Closing/reopening preserves the stable project ID, not old authority.
	const reopened = await first.evaluate(() => {
		const fixture = window.manifestFixture;
		fixture.close('first');
		const next = fixture.open('first');
		fixture.activate('consumers', 'consumer', 'first');
		fixture.connect('fresh', 'first');
		return next;
	});
	expect(reopened.openingId).not.toBe(openings[0][0].openingId);
	expect(await first.evaluate(() => window.manifestFixture.leaseAborted('first'))).toBe(true);
	expect(await commandFailure(first, 'first')).toBe('revoked');
	expect(await first.evaluate(() => window.manifestFixture.leaseRead('fresh'))).toBe(
		reopened.openingId,
	);
	expect(await first.evaluate(() => window.manifestFixture.leaseRead('second'))).toBe(
		openings[0][1].openingId,
	);
	const afterReopen = await summary(first);
	const closedOpeningContexts = afterReopen.contexts.filter(
		(ctx) => ctx.project?.openingId === openings[0][0].openingId,
	);
	expect(closedOpeningContexts.every((ctx) => ctx.aborted)).toBe(true);
	expect(afterReopen.callbacks['services/global:application']).toBe(1);
	expect(afterReopen.callbacks['consumers/panel:application']).toBe(1);
	expect(afterReopen.rows.some((row) => row.project?.openingId === openings[0][0].openingId)).toBe(
		false,
	);

	const plan = await first.evaluate(() =>
		window.manifestFixture.plan('services', 'editor', 'first'),
	);
	expect(plan.length).toBeGreaterThan(1);
	const refused = await first.evaluate(() => {
		try {
			window.manifestFixture.deactivate('services', 'editor', 'first');
			return false;
		} catch {
			return true;
		}
	});
	expect(refused).toBe(true);
	expect(await first.evaluate(() => window.manifestFixture.read('first'))).toBe(reopened.openingId);
	await first.evaluate(() =>
		window.manifestFixture.deactivate('services', 'editor', 'first', true),
	);
	const afterCascade = await summary(first);
	expect(afterCascade.events.slice(-2)).toEqual([
		'cleanup:consumers/consumer:first',
		'cleanup:services/editor:first',
	]);
	expect(await second.evaluate(() => window.manifestFixture.execute('first', 'still-live'))).toBe(
		'still-live',
	);

	for (const page of [first, second]) {
		await page.getByRole('button', { name: 'Dispose owner', exact: true }).click();
		await expect(page.getByTestId('manifest-summary')).toContainText('"disposed":true');
		const final = await summary(page);
		expect(final.rows).toEqual([]);
		expect(final.contexts.every((ctx) => ctx.aborted)).toBe(true);
		// Denied command attempts may produce safe diagnostic metadata, not payloads.
		expect(JSON.stringify(final.diagnostics)).not.toContain('must not execute');
		const cleanupEvents = final.events.filter((event) => event.startsWith('cleanup:'));
		const callbackCounts = Object.values(final.callbacks);
		const totalCallbacks = callbackCounts.reduce((sum, count) => sum + count, 0);
		expect(cleanupEvents.length).toBe(totalCallbacks);
		expect(await page.evaluate(() => window.manifestFixture.leaseAborted('second'))).toBe(true);
	}
	expect(pageErrors).toEqual([]);
});
