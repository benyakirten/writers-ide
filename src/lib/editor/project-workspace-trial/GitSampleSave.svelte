<script lang="ts">
	import type { DesktopProjectSnapshot } from './desktop-project';
	import { saveGitSample, type GitSaveReceipt } from './git-inspection';
	import SavedRevisionCopy from './SavedRevisionCopy.svelte';

	type Props = { revision: number; openedCommit: string; capture: () => DesktopProjectSnapshot };
	const { revision, openedCommit, capture }: Props = $props();
	let acknowledged = $state<GitSaveReceipt & { revision: number }>();
	const currentCommit = $derived(acknowledged?.commit ?? openedCommit);
	const hasPendingEdits = $derived(revision !== (acknowledged?.revision ?? 0));
	const visibleFilesStale = $derived(acknowledged?.visibleFilesCurrent === false);
	const stale = $derived(visibleFilesStale || acknowledged?.indexCurrent === false);
	let saving = $state(false);
	let failure = $state('');

	async function save(): Promise<void> {
		if (saving || stale || !hasPendingEdits) {
			return;
		}
		const snapshot = capture();
		const base = currentCommit;
		saving = true;
		failure = '';
		try {
			const receipt = await saveGitSample(base, snapshot);
			acknowledged = { ...receipt, revision: snapshot.revision };
		} catch (error) {
			failure = error instanceof Error ? error.message : String(error);
		} finally {
			saving = false;
		}
	}
</script>

<section aria-label="Git sample save">
	<h3>Git sample save</h3>
	<button type="button" onclick={save} disabled={saving || stale || !hasPendingEdits}>
		Save Git Sample
	</button>
	<div role="status">
		{#if saving}
			<p>Saving the captured chapter text and outline…</p>
		{:else}
			<p>Saved commit <code>{currentCommit}</code></p>
		{/if}
		{#if hasPendingEdits}
			<p>This project has pending edits.</p>
		{:else}
			<p>There are no pending edits.</p>
		{/if}
	</div>
	{#if stale}
		{#if visibleFilesStale}
			<p role="alert">Saved, but the visible files are out of date.</p>
		{:else}
			<p role="alert">Saved, but the Git staging index is out of date.</p>
		{/if}
		<p>
			Save is blocked for this session. You can copy the saved commit without replacing the visible
			files.
		</p>
		<SavedRevisionCopy />
	{:else if failure}
		<p role="alert">Could not confirm Save: {failure} Your working draft is still open.</p>
	{/if}
	<p>Quitting does not save pending edits.</p>
</section>

<style>
	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}

	code {
		overflow-wrap: anywhere;
	}

	button:disabled {
		opacity: 0.65;
	}
</style>
