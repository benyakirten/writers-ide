<script lang="ts">
	import { onDestroy } from 'svelte';
	import { startSimulatedWrite, type DraftSnapshot } from './simulated-writer';

	type Props = { revision: number; capture: () => DraftSnapshot };
	const { revision, capture }: Props = $props();
	const receiptLimit = 2000;
	let pending = $state.raw<ReturnType<typeof startSimulatedWrite>>();
	let completed = $state.raw<DraftSnapshot>();
	let failedRevision = $state<number>();
	let showReceipt = $state(false);
	const receiptJson = $derived(
		showReceipt && completed && completed.doc.content.size <= receiptLimit
			? JSON.stringify(completed.doc.toJSON(), null, 2)
			: null,
	);

	async function requestSave(): Promise<void> {
		if (pending) {
			return;
		}
		const snapshot = capture();
		const write = startSimulatedWrite(snapshot);
		pending = write;
		failedRevision = undefined;

		const result = await write.result;
		if (pending !== write) {
			return;
		}
		pending = undefined;
		if (result.outcome === 'completed') {
			completed = result.snapshot;
		} else if (result.outcome === 'failed') {
			failedRevision = write.revision;
		}
	}

	onDestroy(() => {
		pending?.finish('cancelled');
		pending = undefined;
	});
</script>

<section aria-label="Simulated save">
	<h3>Simulated save</h3>
	<p>Nothing is written to disk.</p>
	<div class="actions">
		<button type="button" onclick={requestSave} disabled={!!pending}>Start simulated save</button>
		{#if pending}
			<button type="button" onclick={() => pending?.finish('completed')}
				>Complete simulated save</button
			>
			<button type="button" onclick={() => pending?.finish('failed')}>Fail simulated save</button>
		{/if}
	</div>
	<p role="status">
		{#if pending}
			Simulated write paused at revision {pending.revision}.
		{:else if failedRevision !== undefined}
			Simulated write failed for revision {failedRevision}. You can try again.
		{:else if completed}
			Simulated write completed for revision {completed.revision}.
		{:else}
			No simulated write has completed.
		{/if}
		{#if revision !== (completed?.revision ?? 0)}
			Draft revision {revision} is pending.
		{:else}
			Draft revision {revision} has no pending edits.
		{/if}
	</p>
	{#if completed}
		<details bind:open={showReceipt}>
			<summary>Last simulated write: revision {completed.revision}</summary>
			{#if showReceipt}
				{#if receiptJson}
					<pre aria-label="Captured authored document">{receiptJson}</pre>
				{:else}
					<p>The captured chapter is too long to show here.</p>
				{/if}
			{/if}
		</details>
	{/if}
</section>

<style>
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
		margin-block: 0.5rem;
	}

	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}

	button:disabled {
		opacity: 0.65;
	}

	pre {
		overflow: auto;
		max-block-size: 12rem;
	}
</style>
