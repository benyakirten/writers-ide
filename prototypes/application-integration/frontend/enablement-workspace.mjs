import { Channel } from '@tauri-apps/api/core';
import { defineSveltePresentation } from '@writers-ide/plugins/svelte';
import { EnablementLiveWindow } from '../../../src/lib/plugins/enablement/live/enablement-live-window.ts';
import {
	createApplicationComponentHost,
	applicationComponentPlacementId,
} from '../../../src/lib/plugins/host/application-component-host.svelte.ts';
import { BarItemRegistry } from '../../../src/lib/editor/state/docking/bar-item-registry.svelte.ts';
import { TabStateRegistry } from '../../../src/lib/editor/state/tabs/tab-state-registry.svelte.ts';
import { createWorkbench } from '../../../packages-js/layout/src/workbench.svelte.ts';
import { control, decode, denialCases, PACKAGE_ID } from './enablement-wire.mjs';
import { EnablementOwner } from './enablement-owner.mjs';
import { createWorkspaceTransport } from './workspace-transport.mjs';
import { button, element, invoke, report, start, status } from './ui.mjs';
import { installHarness } from './enablement-harness.mjs';
import { createDocument } from './enablement-document.mjs';
import Presentation from './enablement-presentation.svelte';

export async function run() {
	const identity = await start('workspace');
	if (globalThis.__ENABLEMENT_FIXTURE__.holdAttachment) {
		// Native identifies the actual document in Attach. Only the second workspace
		// is held by its initialization script; no plugin code has run here.
		while (globalThis.__ENABLEMENT_FIXTURE__.holdAttachment && !globalThis.__enablementAttach) {
			await new Promise((resolve) => setTimeout(resolve, 20));
		}
	}
	const client = control(identity, invoke);
	const events = new Channel();
	let chain = Promise.resolve();
	let owner;
	let eventFailure = null;
	let skipRenewal = false;
	let delayPrepare = false;
	let duplicateDelivery = false;
	let lastDelivery = null;
	let lastApplied = null;
	const queued = [];
	const documents = new Map();
	const contexts = new Map();
	const attempts = new Map();

	const placements = new Map();
	let failProvider = false;
	function receive(raw) {
		const value = decode(raw, 1024 * 1024);
		if (!owner) {
			queued.push(value);
			return;
		}
		// Invalidation closes admission on receipt, not behind an awaited older event.
		if (value.kind === 'invalidate' || value.kind === 'stop') {
			owner.current = false;
			owner.generation++;
			if (owner.record) {
				owner.record.valid = false;
			}
		}
		chain = chain
			.then(() => handle(value))
			.catch((error) => {
				eventFailure = {
					code: error?.code ?? 'frontend-error',
					message: String(error?.message ?? error).slice(0, 512),
				};
				owner.current = false;
				if (owner.record) {
					owner.record.valid = false;
				}
				status.textContent = `Enablement unavailable: ${eventFailure.message}`;
			});
	}
	events.onmessage = receive;
	const initial = await client.send({ kind: 'attach' }, events);
	const transport = createWorkspaceTransport({
		session: identity.session,
		invoke,
		channel(callback) {
			const channel = new Channel();
			channel.onmessage = callback;
			return channel;
		},
	});
	await transport.reattach();
	function activate(context) {
		if (
			context.native.projectFiles !== null ||
			context.native.externalLinks !== null ||
			!Object.isFrozen(context.native)
		) {
			throw new Error('Fixture callbacks must have no native authority');
		}
		const id = context.identity.componentId;
		const key = `${id}:${context.project?.openingId ?? 'application'}`;
		attempts.set(key, (attempts.get(key) ?? 0) + 1);
		if (id === 'provider') {
			if (failProvider) {
				throw new Error('Injected real provider setup failure');
			}
			context.apis.provide({ id: 'enablement/value', major: 1 }, () => ({
				read: () => context.identity.activationId,
			}));
		}
		if (id === 'required') {
			const presentation = defineSveltePresentation(Presentation, {
				label: 'Required fixture tools',
			});
			context.contributions.toolbar({
				id: 'tools',
				name: 'Fixture tools',
				horizontal: { presentation, size: 1 },
				vertical: { presentation, size: 2 },
			});
		}
		if (id === 'editor') {
			const document = documents.get(context.project.openingId);
			if (!document) {
				throw new Error('Application document must predate activation');
			}
			context.contributions.view({
				id: 'manuscript',
				name: 'Retained manuscript',
				presentation: defineSveltePresentation(Presentation, { label: 'Retained manuscript' }),
			});
		}
		contexts.set(context.identity.activationId, context);
		context.own(() => contexts.delete(context.identity.activationId));
	}
	const entries = ['provider', 'required', 'optional', 'editor'].map((componentId) => ({
		packageId: PACKAGE_ID,
		componentId,
		entry: `${componentId}.js`,
		implementation: { activate },
	}));
	const bars = new BarItemRegistry();
	const views = new TabStateRegistry();
	const workbench = createWorkbench({
		registry: bars,
		generateId: () => crypto.randomUUID(),
		unknownItemTitle: () => 'Unavailable fixture item',
		newBarTitle: () => 'Fixture tools',
	});
	const retainedBar = workbench.horizontal.add(
		{ id: 'retained-fixture-bar', height: 42, data: [] },
		'WINDOW_BLOCK_END',
	);
	const gatedLedger = new Proxy(transport.client.ledger, {
		get(target, property) {
			const value = Reflect.get(target, property, target);
			if (property === 'admit') {
				return (...args) => {
					if (
						!owner?.current ||
						owner.closed ||
						!live.ready ||
						!live.bridge.host.setupObservationHealthy ||
						performance.now() >= owner.lease
					) {
						throw new Error('Enablement source/lease admission closed');
					}
					return value.apply(target, args);
				};
			}
			return typeof value === 'function' ? value.bind(target) : value;
		},
	});
	const live = new EnablementLiveWindow(
		initial.document,
		initial.document,
		initial.base.catalog,
		entries,
		(recordSetup) =>
			createApplicationComponentHost({
				bars,
				views,
				resourceSettingsClient: { ledger: gatedLedger, dispose: () => transport.client.dispose() },
				recordSetup,
			}),
		(external) => owner?.changed(external),
	);
	owner = new EnablementOwner(live, async (operation) => {
		const result = await client.send(operation);
		if (operation.kind === 'applied') {
			lastApplied = structuredClone(operation);
		}
		return result;
	});
	live.initialize();
	owner.synchronize(initial);
	owner.lease = performance.now() + initial.leaseMs;
	await client.send({
		kind: 'statusAck',
		attachment: owner.attachment,
		sequence: initial.statusSequence,
	});
	await owner.retire(initial.retireThrough);
	await owner.observe();
	for (const value of queued) {
		receive(JSON.stringify(value));
	}
	async function refresh(_retirement, ownedAction = null) {
		owner.current = false;
		const sync = await client.send({ kind: 'synchronize', attachment: owner.attachment });
		owner.synchronize(sync);
		await owner.observe(ownedAction);
		// The observation may reveal receipt of a Prepare whose ACK was lost.
		// Reacquire the challenge against that reported local high-water.
		const reconciled = await client.send({ kind: 'synchronize', attachment: owner.attachment });
		if (reconciled.retireThrough?.challenge) {
			await owner.retire(reconciled.retireThrough);
		}
		await owner.observe(ownedAction);
		eventFailure = null;
	}
	async function handle(value) {
		if (value.service !== owner.service) {
			throw new Error('Foreign service event');
		}
		if (value.kind === 'invalidate' || value.kind === 'stop') {
			if (value.kind === 'stop') {
				owner.closed = true;
			}
			return;
		}
		if (!owner.matches(value)) {
			throw new Error('Foreign document/attachment event');
		}
		if (value.kind === 'prepare') {
			if (delayPrepare) {
				delayPrepare = false;
				// Establish the real local fence at receipt, but hold its ACK past expiry.
				const send = owner.send;
				owner.send = async (operation) => {
					await new Promise((resolve) => setTimeout(resolve, 5200));
					return send(operation);
				};
				try {
					await owner.prepare(value);
				} finally {
					owner.send = send;
				}
			} else {
				await owner.prepare(value);
			}
		} else if (value.kind === 'apply' || value.kind === 'advanceAndApply') {
			lastDelivery = structuredClone(value);
			await owner.apply(value);
			if (duplicateDelivery) {
				duplicateDelivery = false;
				await owner.apply(value);
			}
		} else if (value.kind === 'release') {
			await refresh(value.retireThrough, value.action);
		} else {
			throw new Error('Unknown enablement event');
		}
	}
	async function open(projectId) {
		const sync = await client.send({ kind: 'synchronize', attachment: owner.attachment });
		const ticket = await client.send({
			kind: 'openingReserve',
			attachment: owner.attachment,
			sequence: sync.nextOpeningSequence,
			project: projectId,
		});
		const reference = live.open(
			projectId,
			initial.base.projects.find((project) => project.id === projectId).name,
		);
		const container = element('section');
		documents.set(
			reference.openingId,
			createDocument(container, `Manuscript ${reference.openingId}`),
		);
		owner.openings.push({
			ticket: ticket.ticket,
			opening: reference.openingId,
			project: projectId,
		});
		owner.generation++;
		await client.send({
			kind: 'openingUpdate',
			attachment: owner.attachment,
			ticket: ticket.ticket,
			state: 'live',
			opening: reference.openingId,
			referenceClosed: false,
			definitionsRemoved: false,
		});
		await owner.observe();
	}
	// Opening admission can race a genuine automatic pass; retry only a known Busy refusal.
	for (const projectId of initial.document === 'workspace-a'
		? ['project-1', 'project-2']
		: ['project-1']) {
		const deadline = performance.now() + 12000;
		for (;;) {
			try {
				await open(projectId);
				break;
			} catch (error) {
				if (error?.code !== 'busy' || performance.now() >= deadline) {
					throw error;
				}
				await new Promise((resolve) => setTimeout(resolve, 100));
			}
		}
	}
	function capture() {
		for (const record of live.bridge.host.presentations()) {
			const id = applicationComponentPlacementId(record.placementId);
			placements.set(id, { id, kind: record.kind, project: record.project?.id ?? null });
			if (record.kind === 'toolbar' && !retainedBar.data.has(id)) {
				if (!retainedBar.data.append(id)) {
					throw new Error('Fixture toolbar capacity exceeded');
				}
			}
		}
		const optional = live
			.instances()
			.filter((row) => row.componentId === 'optional')
			.map((row) => ({
				...row,
				value: row.activationId
					? (contexts
							.get(row.activationId)
							?.apis.get('provider', { id: 'enablement/value', major: 1 })
							?.read() ?? null)
					: null,
			}));
		return {
			document: initial.document,
			service: owner.service,
			attachment: owner.attachment,
			observation: owner.observation(),
			attempts: Object.fromEntries(attempts),
			optional,
			documents: [...documents].map(([opening, document]) => ({ opening, ...document.snapshot() })),
			placements: [...placements.values()],
			toolbarLayout: {
				bar: retainedBar.id,
				height: retainedBar.height,
				ids: [...retainedBar.data.ids],
				availableSpace: retainedBar.data.availableSpace,
				sizes: retainedBar.data.ids.map((id) => ({
					id,
					horizontal: bars.size(id, false),
					vertical: bars.size(id, true),
				})),
			},
			registeredBars: Object.keys(bars.items),
			registeredViews: Object.keys(views.items),
			eventFailure,
		};
	}
	async function reattach() {
		owner.current = false;
		if (owner.record) {
			owner.record.valid = false;
		}
		const attached = await client.send({ kind: 'attach' }, events);
		owner.synchronize(attached);
		owner.lease = performance.now() + attached.leaseMs;
		await client.send({
			kind: 'statusAck',
			attachment: owner.attachment,
			sequence: attached.statusSequence,
		});
		await refresh();
		eventFailure = null;
		return capture();
	}
	async function campaignRequest(request) {
		if (request.kind === 'renewForBudget') {
			return client.send({
				kind: 'renew',
				attachment: owner.attachment,
				challenge: crypto.randomUUID(),
			});
		}
		if (request.kind === 'snapshot') {
			await chain;
			return capture();
		}
		if (request.kind === 'failProvider') {
			failProvider = request.value;
			return capture();
		}
		if (request.kind === 'edit') {
			for (const document of documents.values()) {
				document.edit();
			}
			return capture();
		}
		if (request.kind === 'undoRedo') {
			return [...documents].map(([opening, document]) => ({ opening, ...document.undoRedo() }));
		}
		if (request.kind === 'reattach') {
			return reattach();
		}
		if (request.kind === 'refresh') {
			await chain;
			await refresh();
			return capture();
		}
		if (request.kind === 'prepareExpiry') {
			delayPrepare = true;
			return capture();
		}
		if (request.kind === 'duplicateDelivery') {
			duplicateDelivery = true;
			return capture();
		}
		if (request.kind === 'lateAck') {
			if (!lastApplied) {
				throw new Error('No retained ACK');
			}
			return client.send(lastApplied);
		}
		if (request.kind === 'oldDelivery') {
			if (!lastDelivery) {
				throw new Error('No retained delivery');
			}
			return owner.apply(lastDelivery);
		}
		if (request.kind === 'sourceABA') {
			owner.current = false;
			owner.generation++;
			owner.current = true;
			owner.generation++;
			await owner.observe();
			return capture();
		}
		if (request.kind === 'lostHistory') {
			const observation = owner.observation();
			const failed = observation.instances.find((row) => row.history.setup === 'failed');
			if (!failed) {
				throw new Error('No real failed setup to test');
			}
			failed.history.setup = 'not-run';
			observation.generation = (++owner.generation).toString();
			return client.send({ kind: 'observe', attachment: owner.attachment, observation });
		}
		if (request.kind === 'stopProvider') {
			const provider = live.rows.find((row) => row.component.componentId === 'provider');
			const activation = live.bridge.host.get(provider.slotId)?.instanceId;
			if (!activation) {
				throw new Error('No active provider lifetime');
			}
			owner.current = false;
			if (owner.record) {
				owner.record.valid = false;
			}
			for (const row of live.rows) {
				if (row.component.componentId === 'provider' || row.component.componentId === 'required') {
					row.blocked = true;
				}
			}
			owner.generation++;
			// Fixture prerequisite loss is stop-only and activation-bound. Return must
			// use a new native pass; this path never calls activate or changes choices.
			if (live.bridge.host.get(provider.slotId)?.instanceId === activation) {
				live.bridge.host.deactivate(provider.slotId, { cascade: true });
			}
			await owner.observe();
			return capture();
		}
		if (request.kind === 'freeze') {
			skipRenewal = true;
			const deadline = performance.now() + 31000;
			while (performance.now() < deadline) {
				/* Deliberately block this actual WebView. */
			}
			const before = transport.client.ledger.snapshot();
			let denied = false;
			try {
				const reservation = gatedLedger.admit('freeze', 'freeze');
				reservation.release();
			} catch {
				denied = true;
			}
			owner.current = false;
			if (owner.record) {
				owner.record.valid = false;
			}
			return { denied, before, after: transport.client.ledger.snapshot(), owner: capture() };
		}
		throw new Error('Unknown workspace campaign request');
	}
	installHarness(identity, campaignRequest);
	element('h1', `Native enablement ${initial.document}`);
	element(
		'p',
		'Verified marker resources are not the compiled callbacks used here. No verified executable loader is claimed.',
	);
	button('Current complete local observation', () => {
		status.textContent = JSON.stringify(capture());
	});
	button('Explicit transport reattachment (retain host/history)', reattach);
	let renewal = false;
	const timer = setInterval(() => {
		if (owner.closed || renewal || skipRenewal) {
			return;
		}
		if (performance.now() >= owner.lease) {
			owner.current = false;
			if (owner.record) {
				owner.record.valid = false;
			}
			return;
		}
		renewal = true;
		const sent = performance.now();
		const expires = owner.lease;
		owner.lease = Math.min(expires, sent + 5000);
		void client
			.send({ kind: 'renew', attachment: owner.attachment, challenge: crypto.randomUUID() })
			.then(
				(value) => {
					if (performance.now() < Math.min(expires, sent + 5000) && value.valid) {
						owner.lease = sent + value.leaseMs;
					} else {
						owner.current = false;
					}
				},
				() => {
					owner.current = false;
				},
			)
			.finally(() => {
				renewal = false;
			});
	}, 10000);
	window.addEventListener(
		'pagehide',
		() => {
			owner.closed = true;
			owner.current = false;
			clearInterval(timer);
			live.dispose();
			for (const document of documents.values()) {
				document.dispose();
			}
		},
		{ once: true },
	);
	const denials = await denialCases(identity, invoke, client);
	await report(identity, [
		{
			name: 'enablement-workspace-real-host',
			ok: live.ready && live.bridge.host.list().length > 0,
		},
		{
			name: 'enablement-workspace-native-openings',
			ok: owner.openings.length === (initial.document === 'workspace-a' ? 2 : 1),
		},
		{ name: 'enablement-workspace-complete-observation', ok: !eventFailure && owner.current },
		...denials,
	]);
}
