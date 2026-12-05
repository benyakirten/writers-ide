import { Channel } from '@tauri-apps/api/core';
import { installHarness } from './enablement-harness.mjs';
import { control, decode, PACKAGE_ID } from './enablement-wire.mjs';
import { defaults, payload } from './wire.mjs';
import { button, element, invoke, report, start, status } from './ui.mjs';

export async function run() {
	const identity = await start('manager');
	const client = control(identity, invoke);
	const initial = await client.send({ kind: 'attach' });
	let sequence = BigInt(initial.nextActionSequence);
	let review = null;
	let busy = false;
	let pending = null;
	let lastConfirmation = null;
	let lastReview = null;
	let lastOperation = null;
	let reviewExpires = 0;
	element('h1', 'Native enablement manager');
	element(
		'p',
		'Rust owns the plan and saved result. Runtime application is reported separately. These are trusted compiled callbacks, not execution of verified package bytes.',
	);
	const component = element('select');
	for (const row of initial.base.catalog.components) {
		const option = element('option', row.displayName, component);
		option.value = row.componentId;
	}
	const project = element('select');
	for (const row of initial.base.projects) {
		const option = element('option', row.name, project);
		option.value = row.id;
	}
	const choice = element('select');
	for (const value of ['enabled', 'disabled', 'inherit']) {
		const option = element('option', value, choice);
		option.value = value;
	}
	element(
		'p',
		'Review a prerequisite recheck to list current failed or blocked instances. Retry affects only the selected instance and its required provider closure.',
	);
	const retryInstance = element('select');
	retryInstance.id = 'enablement-retry-target';
	const display = element('pre');
	display.id = 'enablement-review';
	const configuration = element('pre');
	configuration.id = 'enablement-configuration';
	const runtime = element('pre');
	runtime.id = 'enablement-runtime';
	const consent = element('input');
	consent.type = 'checkbox';
	element(
		'span',
		'I approve the complete displayed effects, including required-provider changes and cascade stops.',
	);
	async function build(operation) {
		lastOperation = structuredClone(operation);
		busy = true;
		confirm.disabled = true;
		review = null;
		try {
			review = await client.send(operation);
			lastReview = review;
			reviewExpires = performance.now() + review.expiresInMs;
			display.textContent = JSON.stringify(review, null, 2);
			retryInstance.replaceChildren();
			for (const row of review.plan.instances.filter((row) => row.observed.status !== 'active')) {
				const option = element(
					'option',
					`${row.componentId}: ${row.windowName}, ${row.projectId ?? 'application'}`,
					retryInstance,
				);
				option.value = JSON.stringify({
					packageId: row.packageId,
					componentId: row.componentId,
					projectId: row.projectId,
					windowId: row.windowId,
					openingId: row.openingId,
				});
			}
			consent.checked = false;
		} finally {
			busy = false;
			confirm.disabled = !review;
		}
	}
	button('Review application choice', () => {
		if (choice.value === 'inherit') {
			throw new Error('Application choice cannot Inherit');
		}
		return build({
			kind: 'review',
			request: {
				kind: 'application-choice',
				component: { packageId: PACKAGE_ID, componentId: component.value },
				choice: choice.value,
			},
		});
	}).id = 'enablement-review-application';
	button('Review project override', () =>
		build({
			kind: 'review',
			request: {
				kind: 'project-choice',
				component: { packageId: PACKAGE_ID, componentId: component.value },
				projectId: project.value,
				choice: choice.value,
			},
		}),
	).id = 'enablement-review-project';
	button('Review prerequisite recheck', () =>
		build({ kind: 'review', request: { kind: 'recheck' } }),
	).id = 'enablement-review-recheck';
	button('Review exact instance Retry', () => {
		if (!retryInstance.value) {
			throw new Error('Review current runtime status and select an inactive instance');
		}
		return build({
			kind: 'review',
			request: { kind: 'retry', instance: JSON.parse(retryInstance.value) },
		});
	}).id = 'enablement-review-retry';
	for (const policy of ['automatic', 'manual']) {
		button(`Review ${policy} retry policy`, () => build({ kind: 'policyReview', policy }));
	}
	async function submit(monitor = true) {
		if (busy || !review || !consent.checked) {
			throw new Error('Review and explicit consent required');
		}
		busy = true;
		confirm.disabled = true;
		const current = sequence.toString();
		try {
			pending = current;
			lastConfirmation = {
				kind: 'confirm',
				review: review.review,
				sequence: current,
				consent: true,
			};
			const result = await client.send(lastConfirmation);
			sequence++;
			configuration.textContent = JSON.stringify(result.durable);
			runtime.textContent = JSON.stringify(result.runtime);
			review = null;
			if (monitor) {
				void terminal(pending).catch((error) => {
					status.textContent = `Result unavailable; query the retained operation: ${error.message ?? error.code}`;
				});
			}
			return result;
		} catch (error) {
			if (
				monitor &&
				['review-expired', 'stale-review', 'review-changed', 'renewed-review-required'].includes(
					error?.code,
				) &&
				lastOperation
			) {
				await build(lastOperation);
				status.textContent =
					'Review rebuilt for the original target. Read the new effects and confirm again.';
			} else {
				throw error;
			}
		} finally {
			busy = false;
		}
	}
	window.addEventListener('focus', () => {
		if (review && !busy && performance.now() >= reviewExpires && lastOperation) {
			void build(lastOperation).catch((error) => {
				status.textContent = `Review refresh failed: ${error.code ?? error.message}`;
			});
		}
	});
	const confirm = button('Confirm retained native review', submit);
	confirm.id = 'enablement-confirm';
	confirm.disabled = true;
	button('Query retained operation (does not repeat effects)', async () => {
		if (!pending) {
			throw new Error('No operation identity retained');
		}
		const result = await client.send({ kind: 'result', sequence: pending });
		configuration.textContent = JSON.stringify(result.durable, null, 2);
		runtime.textContent = JSON.stringify(result.runtime, null, 2);
	});
	button('Save default resource limits through broker', async () => {
		const snapshot = await invoke(
			'settings_read',
			payload({ version: 1, session: identity.session }),
		);
		const result = await client.send({
			kind: 'resourceSave',
			sequence: sequence.toString(),
			expectedRevision: snapshot.revision,
			settings: defaults,
		});
		pending = sequence.toString();
		sequence++;
		configuration.textContent = JSON.stringify(result.durable);
		void terminal(pending).catch((error) => {
			status.textContent = `Resource result unavailable; query retained receipt: ${error.code ?? error.message}`;
		});
	});
	button('Refresh native runtime status', async () => {
		const value = await client.send({ kind: 'status' });
		runtime.textContent = JSON.stringify(value, null, 2);
	});
	status.textContent =
		'Native catalog attached. Confirmation needs a complete healthy workspace capture.';
	async function terminal(sequence) {
		const deadline = performance.now() + 14000;
		let durableObserved = null;
		for (;;) {
			const result = await client.send({ kind: 'result', sequence });
			if (result.durable.kind !== 'pending' && !durableObserved) {
				durableObserved = {
					durable: result.durable,
					runtime: { kind: result.runtime.kind },
					terminal: result.terminal,
				};
				configuration.textContent = JSON.stringify(result.durable, null, 2);
			}
			runtime.textContent = JSON.stringify(result.runtime, null, 2);
			if (result.terminal) {
				return {
					review: lastReview,
					confirmation: lastConfirmation,
					receipt: result,
					durableObserved,
				};
			}
			if (performance.now() >= deadline) {
				throw new Error('Native result reporting deadline');
			}
			await new Promise((resolve) => setTimeout(resolve, 25));
		}
	}
	async function campaignRequest(request) {
		if (request.kind === 'retiredRequest') {
			const payload = JSON.stringify({
				version: 1,
				session: request.session ?? identity.session,
				service: request.service,
				operation: request.operation,
			});
			return decode(await invoke('enablement_control', { payload, events: new Channel() }));
		}
		if (request.kind === 'initial') {
			return initial;
		}
		if (request.kind === 'current') {
			return client.send({ kind: 'attach' });
		}
		if (request.kind === 'confirmReview') {
			return client.send({
				kind: 'confirm',
				review: request.review,
				sequence: sequence.toString(),
				consent: true,
			});
		}
		if (request.kind === 'status') {
			return client.send({ kind: 'status' });
		}
		if (request.kind === 'review') {
			await build(request.operation);
			return review;
		}
		if (request.kind === 'confirmPending') {
			consent.checked = true;
			const accepted = await submit(false);
			return { review: lastReview, confirmation: lastConfirmation, pending: accepted };
		}
		if (request.kind === 'confirm') {
			consent.checked = true;
			await submit(false);
			return terminal(pending);
		}
		if (request.kind === 'execute') {
			await build(request.operation);
			consent.checked = true;
			await submit(false);
			return terminal(pending);
		}
		if (request.kind === 'duplicateConfirm') {
			return client.send(lastConfirmation);
		}
		if (request.kind === 'query') {
			return client.send({ kind: 'result', sequence: request.sequence ?? pending });
		}
		if (request.kind === 'resourceSave') {
			const snapshot = await invoke(
				'settings_read',
				payload({ version: 1, session: identity.session }),
			);
			pending = sequence.toString();
			await client.send({
				kind: 'resourceSave',
				sequence: pending,
				expectedRevision: snapshot.revision,
				settings: snapshot.settings,
			});
			sequence++;
			return {
				before: snapshot,
				...(await terminal(pending)),
				after: await invoke('settings_read', payload({ version: 1, session: identity.session })),
			};
		}
		throw new Error('Unknown manager campaign request');
	}
	installHarness(identity, campaignRequest);
	await report(identity, [
		{
			name: 'enablement-manager-native-catalog',
			ok: initial.base.catalog.components.length === 8 && initial.base.projects.length === 3,
		},
	]);
}
