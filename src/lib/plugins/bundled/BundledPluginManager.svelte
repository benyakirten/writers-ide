<script lang="ts">
	import { onMount, tick } from 'svelte';
	import {
		BundledEnablementPlanner,
		type EnablementPreview,
		type EnablementRequest,
	} from '../enablement/core/enablement-core';
	import type { BundledManagementSnapshot, BundledPluginManagement } from './bundled-management';
	import type { EnablementBlocker } from '../enablement/planner/model';

	let {
		management,
		autoConfirmRoutineChanges = $bindable(false),
	}: {
		management: BundledPluginManagement;
		autoConfirmRoutineChanges?: boolean;
	} = $props();
	const panelId = $props.id();
	let snapshot = $state.raw<BundledManagementSnapshot | null>(null);
	let review = $state.raw<EnablementPreview | null>(null);
	let error = $state('');
	let submitting = $state(false);
	let consent = $state(false);
	let cancelButton = $state<HTMLButtonElement>();
	let launcher: HTMLButtonElement | null = null;
	let mounted = false;

	const status = $derived.by(() => {
		if (!snapshot?.planningCurrent) {
			return null;
		}
		try {
			// Never use management.review for status: it would replace the owner's held review.
			const planner = new BundledEnablementPlanner(snapshot.planning);
			return planner.preview({ kind: 'recheck' });
		} catch {
			return null;
		}
	});
	const busy = $derived(submitting || snapshot?.pending === true);
	const unavailable = $derived(!snapshot || !status || snapshot.unavailable || snapshot.closed);

	function message(value: unknown): string {
		return value instanceof Error ? value.message : String(value);
	}

	onMount(() => {
		mounted = true;
		const service = management;
		let unsubscribe: (() => void) | undefined;
		try {
			snapshot = service.snapshot();
			unsubscribe = service.subscribe((value) => {
				snapshot = value;
			});
		} catch (cause) {
			error = `Unable to load plugins: ${message(cause)}`;
		}
		return () => {
			mounted = false;
			unsubscribe?.();
			if (review && !submitting) {
				service.cancelReview();
			}
		};
	});

	function name(target: { packageId: string; componentId: string }): string {
		return (
			snapshot?.planning.catalog.components.find(
				(component) =>
					component.packageId === target.packageId && component.componentId === target.componentId,
			)?.displayName ?? `${target.packageId}/${target.componentId}`
		);
	}

	function blockerText(blocker: EnablementBlocker): string {
		switch (blocker.code) {
			case 'required-provider':
				return `Required provider unavailable: ${name(blocker.provider)}`;
			case 'required-publication':
				return `Required API unavailable from ${name(blocker.provider)} (${blocker.alias})`;
			case 'static':
				return `Dependency resolution blocked: ${blocker.reasons.map((reason) => reason.code).join(', ')}`;
			case 'activation-failed':
				return 'Setup failed. Explicit Retry is required.';
			case 'manual-retry':
				return 'Explicit Retry is required.';
			case 'disabled':
				return 'Disabled by session choice.';
			case 'unconfigured':
				return 'No enablement choice.';
			default:
				return `Prerequisite unavailable: ${blocker.code}`;
		}
	}

	async function restoreLauncher(): Promise<void> {
		await tick();
		if (mounted && launcher?.isConnected) {
			launcher.focus();
		}
	}

	async function requestReview(
		request: EnablementRequest,
		button: HTMLButtonElement,
	): Promise<void> {
		if (busy || review || unavailable) {
			return;
		}
		error = '';
		consent = false;
		launcher = button;
		try {
			review = management.review(request);
			if (autoConfirmRoutineChanges && !review.requiresConsent) {
				await confirm();
				return;
			}
			await tick();
			if (mounted && review) {
				cancelButton?.focus();
			}
		} catch (cause) {
			error = message(cause);
		}
	}

	function cancel(): void {
		if (submitting) {
			return;
		}
		management.cancelReview();
		review = null;
		consent = false;
		void restoreLauncher();
	}

	async function confirm(): Promise<void> {
		const held = review;
		if (!held || busy || unavailable || (held.requiresConsent && !consent)) {
			return;
		}
		submitting = true;
		error = '';
		try {
			const result = await management.confirm(held, { consent });
			if (mounted && result.write === 'refused') {
				error =
					'Action refused. The review may be stale or unavailable. Request a fresh review and confirm again.';
			}
		} catch (cause) {
			if (mounted) {
				error = `${message(cause)}. Request a fresh review and confirm again.`;
				management.cancelReview();
			}
		} finally {
			if (mounted) {
				review = null;
				submitting = false;
				consent = false;
				void restoreLauncher();
			}
		}
	}
</script>

<section aria-labelledby={`${panelId}-heading`} class="plugin-manager" aria-busy={busy}>
	<h2 id={`${panelId}-heading`}>Plugin manager</h2>
	<p>These are trusted bundled plugins running in-process. They are not sandboxed.</p>
	<p>Plugin choices apply only to this session. Reloading restores the defaults.</p>
	<p>Disabling a feature preserves the app-owned document and undo history.</p>
	<label>
		<input
			type="checkbox"
			name="auto-confirm-routine-changes"
			bind:checked={autoConfirmRoutineChanges}
			disabled={busy || !!review || unavailable}
			aria-describedby={`${panelId}-auto-confirm-help`}
		/>
		Apply routine changes without confirmation
	</label>
	<p id={`${panelId}-auto-confirm-help`}>
		Enabling disabled required providers or stopping dependent features still requires confirmation.
		This preference resets on reload.
	</p>
	{#if error}<p role="alert">{error}</p>{/if}
	{#if unavailable}<p role="alert">
			Plugin management is unavailable. Current runtime status cannot be confirmed.
		</p>{/if}
	{#if busy}<p>Applying reviewed action… Closing this panel does not cancel it.</p>{/if}

	{#if review}
		<section role="group" aria-labelledby={`${panelId}-review`} class="review">
			<h3 id={`${panelId}-review`}>Review plugin change</h3>
			<h4>Session choice changes</h4>
			<ul>
				{#each review.changes as change}
					<li>
						{name(change.component)}: {change.before} → {change.after}{change.reason ===
						'required-provider'
							? ' (required provider)'
							: ''}
					</li>
				{:else}<li>No choice changes. Existing session intent is preserved.</li>{/each}
			</ul>
			<h4>Runtime stops (in order)</h4>
			<ol>
				{#each review.stops as target}<li>{name(target)}</li>{:else}<li>None.</li>{/each}
			</ol>
			<h4>Runtime starts (in order)</h4>
			<ol>
				{#each review.starts as target}<li>{name(target)}</li>{:else}<li>None.</li>{/each}
			</ol>
			{#each review.instances as instance}
				{#each instance.blockers as blocker}<p>{name(instance)}: {blockerText(blocker)}</p>{/each}
			{/each}
			<p>
				Stopping a provider preserves its dependents' session choices. Setup failure does not roll
				back an updated choice.
			</p>
			{#if review.requiresConsent}
				<label
					><input type="checkbox" bind:checked={consent} disabled={busy} />
					{review.stops.length > 0
						? 'I consent to stopping the listed dependent components.'
						: 'I consent to enabling the listed required providers.'}</label
				>
			{/if}
			<button
				type="button"
				onclick={confirm}
				disabled={busy || unavailable || (review.requiresConsent && !consent)}
				>Confirm change</button
			>
			<button type="button" bind:this={cancelButton} onclick={cancel} disabled={busy}>Cancel</button
			>
		</section>
	{/if}

	{#if snapshot?.result}
		<section aria-labelledby={`${panelId}-result`}>
			<h3 id={`${panelId}-result`}>Latest action result</h3>
			<p>
				Choice result: {snapshot.result.write === 'saved-to-memory'
					? 'Updated for this session'
					: snapshot.result.write === 'not-needed'
						? 'Not needed'
						: 'Refused'}
			</p>
			<ul>
				{#each snapshot.result.instances as instance}<li>
						{name(instance)} — Runtime: {instance.outcome}
					</li>{/each}
			</ul>
		</section>
	{/if}

	{#each snapshot?.planning.catalog.components ?? [] as component, index}
		{@const choice = snapshot?.planning.applications.find(
			(row) => row.packageId === component.packageId && row.componentId === component.componentId,
		)?.choice}
		{@const instance = status?.instances.find(
			(row) => row.packageId === component.packageId && row.componentId === component.componentId,
		)}
		{@const failed = instance?.observed.history.setup === 'failed'}
		{@const runtime = !instance
			? 'Unknown'
			: failed
				? 'Setup failed'
				: instance.observed.status === 'active'
					? 'Active'
					: choice === 'enabled' && instance.blockers.length > 0
						? 'Blocked'
						: 'Inactive'}
		<article aria-labelledby={`${panelId}-component-${index}`}>
			<h3 id={`${panelId}-component-${index}`}>{component.displayName}</h3>
			<p>{component.description}</p>
			<dl>
				<dt>Package</dt>
				<dd><code>{component.packageId}</code></dd>
				<dt>Component</dt>
				<dd><code>{component.componentId}</code></dd>
				<dt>Version</dt>
				<dd>
					{snapshot?.planning.catalog.packages.find((row) => row.packageId === component.packageId)
						?.version}
				</dd>
				<dt>Session intent</dt>
				<dd>
					{choice === 'enabled' ? 'Enabled' : choice === 'disabled' ? 'Disabled' : 'Unconfigured'}
				</dd>
				<dt>Runtime</dt>
				<dd role="status">{runtime}</dd>
			</dl>
			<h4>Declared capabilities</h4>
			<ul>
				{#each component.capabilities as capability}<li><code>{capability}</code></li>{:else}<li>
						No contribution capabilities declared.
					</li>{/each}
			</ul>
			<h4>Provided APIs</h4>
			<ul>
				{#each component.provides as api}<li><code>{api.id}</code> v{api.major}</li>{:else}<li>
						No APIs declared.
					</li>{/each}
			</ul>
			<h4>Dependencies</h4>
			<ul>
				{#each component.dependencies as dependency}<li>
						{dependency.optional ? 'Optional' : 'Required'}: {name(dependency.provider)} ({dependency.alias})
					</li>{:else}<li>No dependencies declared.</li>{/each}
			</ul>
			{#if instance && instance.blockers.length > 0}
				<h4>Blockers</h4>
				<ul>
					{#each instance.blockers as blocker}<li>{blockerText(blocker)}</li>{/each}
				</ul>
			{/if}
			<button
				type="button"
				disabled={busy || !!review || unavailable}
				onclick={(event) =>
					requestReview(
						{
							kind: 'application-choice',
							component: { packageId: component.packageId, componentId: component.componentId },
							choice: choice === 'enabled' ? 'disabled' : 'enabled',
						},
						event.currentTarget,
					)}>{choice === 'enabled' ? 'Disable' : 'Enable'} {component.displayName}</button
			>
			{#if failed && instance && choice === 'enabled'}
				<button
					type="button"
					disabled={busy || !!review || unavailable}
					onclick={(event) =>
						requestReview(
							{
								kind: 'retry',
								instance: {
									packageId: instance.packageId,
									componentId: instance.componentId,
									projectId: instance.projectId,
									windowId: instance.windowId,
									openingId: instance.openingId,
								},
							},
							event.currentTarget,
						)}>Retry {component.displayName}</button
				>
			{/if}
		</article>
	{/each}
	{#if snapshot && snapshot.adapterErrors.length > 0}
		<section aria-labelledby={`${panelId}-adapters`} role="alert">
			<h3 id={`${panelId}-adapters`}>Presentation adapter errors</h3>
			<ul>
				{#each snapshot.adapterErrors as adapter}<li>
						<code>{adapter.placementId}</code>: {adapter.message}
					</li>{/each}
			</ul>
		</section>
	{/if}
</section>

<style>
	.plugin-manager,
	.review {
		display: grid;
		gap: 0.75rem;
	}
	article,
	.review {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 1rem;
	}
	dl {
		display: grid;
		grid-template-columns: max-content minmax(0, 1fr);
		gap: 0.25rem 1rem;
	}
	dd {
		margin: 0;
	}
	code {
		overflow-wrap: anywhere;
	}
	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}
	button:disabled {
		opacity: 0.6;
	}
	button:focus-visible,
	input:focus-visible {
		outline: 2px solid currentColor;
		outline-offset: 3px;
	}
</style>
