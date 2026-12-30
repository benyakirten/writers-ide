<script lang="ts">
	import { onMount } from 'svelte';
	import PluginPresentation from '$lib/plugins/presentation/PluginPresentation.svelte';
	import type {
		EnablementInstanceTarget,
		EnablementPreview,
		EnablementRequest,
	} from '$lib/plugins/enablement/planner/model';
	import { createFixture } from './runtime.svelte';
	import { identity } from './input';

	const fixture = createFixture();
	let snapshot = $state.raw(fixture.coordinator.snapshot());
	const managementDisabled = $derived(
		snapshot.unavailable || snapshot.closed || snapshot.pending || !snapshot.planningCurrent,
	);
	let preview = $state.raw<EnablementPreview | null>(null);
	let error = $state('');
	let consent = $state(false);
	let component = $state('consumer');
	let scope = $state('application');
	let choice = $state<'enabled' | 'disabled' | 'inherit'>('enabled');
	let fail = $state(false);
	let blocked = $state(false);
	let omit = $state(false);
	let probe = $state('');
	let saved = $state('');
	function refresh() {
		fixture.capturePlacements();
		probe = JSON.stringify(fixture.probe());
		saved = JSON.stringify(fixture.source.read());
	}
	onMount(() => {
		const unsubscribe = fixture.coordinator.subscribe((value) => {
			snapshot = value;
			refresh();
		});
		return () => {
			unsubscribe();
			void fixture.shutdown();
		};
	});
	function review(request: EnablementRequest) {
		try {
			preview = fixture.coordinator.review(request);
			consent = false;
			error = '';
		} catch (reason) {
			error = String(reason);
		}
	}
	function retry(instance: EnablementInstanceTarget) {
		const { packageId, componentId, projectId, windowId, openingId } = instance;
		review({ kind: 'retry', instance: { packageId, componentId, projectId, windowId, openingId } });
	}
	function reviewChoice() {
		if (scope === 'application') {
			if (choice === 'inherit') {
				error = 'Application defaults require enabled or disabled.';
				return;
			}
			review({ kind: 'application-choice', component: identity(component), choice });
		} else {
			review({ kind: 'project-choice', component: identity(component), projectId: scope, choice });
		}
	}
	async function confirm() {
		if (!preview) {
			return;
		}
		try {
			await fixture.coordinator.confirm(preview, { consent });
			preview = null;
			error = '';
		} catch (reason) {
			error = String(reason);
		}
		refresh();
	}
	async function policy(value: 'automatic' | 'manual') {
		try {
			await fixture.coordinator.setPolicy(value);
			preview = null;
			error = '';
		} catch (reason) {
			error = String(reason);
		}
		refresh();
	}
</script>

<main>
	<h1>Live enablement — in-memory browser fixture</h1>
	<p>
		Two logical window owners in the SAME JavaScript process. Not OS windows, IPC, durable storage
		or a security-isolated manager. Synthetic trusted graph; real application workspace adapters.
	</p>
	<section aria-label="Application-owned management panel">
		<p role="status" data-testid="planning-status">
			{#if snapshot.planningCurrent}
				Planning: current validated capture. Execution availability is reported separately.
			{:else}
				Planning: stale. Complete capture failed. Policy and instance observations below are from
				the last validated snapshot, not current state. Management is unavailable.
			{/if}
		</p>
		<label
			>Component <select aria-label="Component" disabled={managementDisabled} bind:value={component}
				>{#each ['provider', 'consumer', 'optional', 'independent'] as id}<option value={id}
						>{id}</option
					>{/each}</select
			></label
		>
		<label
			>Choice scope <select
				aria-label="Choice scope"
				disabled={managementDisabled}
				bind:value={scope}
				><option value="application">Application default</option
				>{#each ['a', 'b', 'unopened'] as id}<option value={id}>Project {id}</option>{/each}</select
			></label
		>
		<label
			>Choice <select aria-label="Choice" disabled={managementDisabled} bind:value={choice}
				><option>enabled</option><option>disabled</option><option>inherit</option></select
			></label
		>
		<button disabled={managementDisabled} onclick={reviewChoice}>Review choice</button>
		<button disabled={managementDisabled} onclick={() => policy('automatic')}
			>Policy Automatic</button
		>
		<button disabled={managementDisabled} onclick={() => policy('manual')}>Policy Manual</button>
		<p>
			Retry policy: <output data-testid="policy">{snapshot.planning.retryPolicy}</output>. Pending:
			<output data-testid="pending">{String(snapshot.pending)}</output>. Unavailable: {String(
				snapshot.unavailable,
			)}
		</p>
		{#if preview}
			<section aria-label="Full impact review">
				<h2>Required-provider changes, cascade, blockers and exact targets</h2>
				<pre data-testid="review">{JSON.stringify(preview, null, 2)}</pre>
				<label
					><input type="checkbox" disabled={managementDisabled} bind:checked={consent} />I confirm
					required-provider changes and cascade impact</label
				>
				<button disabled={managementDisabled} onclick={confirm}>Confirm reviewed action</button>
			</section>
		{/if}
		<p role="alert" data-testid="error">{error}</p>
		<h2>Saved to memory is not runtime success</h2>
		<pre data-testid="result">{JSON.stringify(snapshot.result, null, 2)}</pre>
		<h2>
			{snapshot.planningCurrent ? 'Current instance observations' : 'Stale instance observations'} (including
			nonselected openings)
		</h2>
		{#each snapshot.planning.instances as instance}
			<div
				data-testid={`instance-${instance.windowId}-${instance.projectId ?? 'app'}-${instance.componentId}`}
				data-status={instance.status}
				data-activation={instance.activationId ?? ''}
			>
				{instance.windowId} / {instance.projectId ?? 'application'} / {instance.componentId}: {instance.status};
				setup {instance.history.setup}; opening {instance.openingId}
				<button
					disabled={managementDisabled}
					aria-label={`Retry ${instance.windowId} ${instance.projectId ?? 'app'} ${instance.componentId}`}
					onclick={() => retry(instance)}>Review exact Retry</button
				>
			</div>
		{/each}
	</section>
	<section aria-label="Source and setup test controls">
		<h2>Explicit fixture driver (not plugin APIs)</h2>
		<label
			><input type="checkbox" bind:checked={fail} onchange={() => fixture.fail(fail)} />Fail
			provider setup</label
		>
		<label
			><input type="checkbox" bind:checked={omit} onchange={() => fixture.omit(omit)} />Omit
			required publication</label
		>
		<label
			><input
				type="checkbox"
				bind:checked={blocked}
				onchange={() => fixture.prerequisite(blocked)}
			/>Block provider permission</label
		>
		<button disabled={snapshot.pending} onclick={() => fixture.hold()}
			>Hold next execution and delivery</button
		>
		<button
			onclick={() => {
				fixture.releaseExecution();
				refresh();
			}}>Release execution</button
		>
		<button
			onclick={() => {
				fixture.releaseDelivery();
				refresh();
			}}>Release delivery</button
		>
		<button onclick={refresh}>Inspect source and optional APIs</button>
	</section>
	{#each ['w1', 'w2'] as windowId}
		{@const assembly = fixture.assemblies.get(windowId)!}
		<section aria-label={`Logical workspace ${windowId}`}>
			<h2>{windowId} — logical owner, same process</h2>
			{#each windowId === 'w1' ? ['a', 'b'] : ['a'] as projectId}<button
					disabled={snapshot.unavailable || snapshot.closed || !snapshot.planningCurrent}
					onclick={() => fixture.select(windowId, projectId)}>Select {windowId} {projectId}</button
				>{/each}
			{#each fixture.placements.filter((row) => row.windowId === windowId) as placement (placement.id)}
				{@const registry = placement.kind === 'view' ? assembly.views : assembly.bars}
				{@const presentation =
					placement.kind === 'view'
						? assembly.views.items[placement.id]?.plugin
						: assembly.bars.items[placement.id]?.horizontal.plugin}
				<div
					data-testid={`placement-${windowId}-${placement.projectId}-${placement.kind}`}
					data-placement={placement.id}
					data-visible={registry.isVisible(placement.id)}
					data-registered={Boolean(registry.items[placement.id])}
					data-cost={placement.kind === 'toolbar' ? assembly.bars.size(placement.id, false) : ''}
				>
					{#if registry.isVisible(placement.id)}
						{#if presentation}<PluginPresentation {presentation} />{:else}<p>
								Disabled placement retained: {placement.id}
							</p>{/if}
					{/if}
				</div>
			{/each}
			<p>Workspace adapter errors: {assembly.errors.length}</p>
		</section>
	{/each}
	<details>
		<summary>Complete observations and in-memory source (includes unopened registration)</summary>
		<pre data-testid="snapshot">{JSON.stringify(snapshot)}</pre>
		<pre data-testid="saved">{saved}</pre>
		<pre data-testid="probe">{probe}</pre>
	</details>
</main>

<style>
	main {
		font-family: sans-serif;
		max-width: 1100px;
		margin: auto;
		padding: 16px;
	}
	section {
		border: 1px solid #aaa;
		padding: 12px;
		margin: 12px 0;
	}
	button,
	select {
		margin: 4px;
		padding: 6px;
	}
	pre {
		max-height: 300px;
		overflow: auto;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	label {
		display: inline-block;
		margin: 4px;
	}
</style>
