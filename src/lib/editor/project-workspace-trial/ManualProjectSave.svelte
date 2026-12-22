<script lang="ts">
	import { writeManualProject, type DesktopProjectSnapshot } from './desktop-project';

	type Props = { revision: number; savedBaseline: number; capture: () => DesktopProjectSnapshot };
	const { revision, savedBaseline, capture }: Props = $props();
	let acknowledged = $state<number>();
	const committed = $derived(acknowledged ?? savedBaseline);
	let pending = $state<number>();
	let failure = $state('');

	async function save(): Promise<void> {
		if (pending !== undefined || revision === committed) {
			return;
		}
		const snapshot = capture();
		const baseRevision = committed;
		pending = snapshot.revision;
		failure = '';
		try {
			const saved = await writeManualProject(baseRevision, snapshot);
			if (saved !== snapshot.revision) {
				throw new Error('The writer acknowledged a different revision.');
			}
			acknowledged = saved;
		} catch (error) {
			failure = error instanceof Error ? error.message : String(error);
		} finally {
			pending = undefined;
		}
	}
</script>

<section aria-label="Sample project save">
	<h3>Sample project save</h3>
	<button type="button" onclick={save} disabled={pending !== undefined || revision === committed}>
		Save Sample Project
	</button>
	<div role="status">
		{#if pending !== undefined}
			<p>Saving revision {pending}…</p>
		{:else}
			<p>Saved project revision {committed}.</p>
		{/if}
		{#if revision !== committed}
			<p>Project revision {revision} is pending.</p>
		{:else}
			<p>Project revision {revision} has no pending edits.</p>
		{/if}
	</div>
	{#if failure}
		<p role="alert">Could not confirm the save: {failure} Your working draft is still open.</p>
	{/if}
	<p>Quitting does not save pending edits.</p>
</section>

<style>
	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}

	button:disabled {
		opacity: 0.65;
	}
</style>
