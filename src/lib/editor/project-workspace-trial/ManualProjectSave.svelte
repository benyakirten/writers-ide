<script lang="ts">
	import {
		checkManualProjectSave,
		writeManualProject,
		type DesktopProjectSnapshot,
	} from './desktop-project';

	type Props = { revision: number; savedBaseline: number; capture: () => DesktopProjectSnapshot };
	const { revision, savedBaseline, capture }: Props = $props();
	let acknowledged = $state<number>();
	const committed = $derived(acknowledged ?? savedBaseline);
	let pending = $state<number>();
	let checking = $state(false);
	let uncertain = $state<{ attempt: string; baseRevision: number; revision: number }>();
	let failure = $state('');
	let notice = $state('');

	async function save(): Promise<void> {
		if (pending !== undefined || uncertain || revision === committed) {
			return;
		}
		const snapshot = capture();
		const baseRevision = committed;
		const attempt = crypto.randomUUID();
		pending = snapshot.revision;
		notice = '';
		failure = '';
		try {
			const saved = await writeManualProject(attempt, baseRevision, snapshot);
			if (saved !== snapshot.revision) {
				throw new Error('The writer acknowledged a different revision.');
			}
			acknowledged = saved;
		} catch (error) {
			uncertain = { attempt, baseRevision, revision: snapshot.revision };
			failure = error instanceof Error ? error.message : String(error);
		} finally {
			pending = undefined;
		}
	}

	async function checkSave(): Promise<void> {
		if (!uncertain || checking) {
			return;
		}
		const { attempt, baseRevision, revision: capturedRevision } = uncertain;
		checking = true;
		try {
			const saved = await checkManualProjectSave(attempt, baseRevision);
			if (saved === null) {
				notice = 'The save did not commit. You can try Save again.';
			} else if (saved === capturedRevision) {
				acknowledged = saved;
			} else {
				throw new Error('The writer confirmed a different revision.');
			}
			uncertain = undefined;
			failure = '';
		} catch (error) {
			failure = error instanceof Error ? error.message : String(error);
		} finally {
			checking = false;
		}
	}
</script>

<section aria-label="Sample project save">
	<h3>Sample project save</h3>
	<button
		type="button"
		onclick={save}
		disabled={pending !== undefined || !!uncertain || revision === committed}
	>
		Save Sample Project
	</button>
	<div role="status">
		{#if pending !== undefined}
			<p>Saving revision {pending}…</p>
		{:else if checking}
			<p>Checking which project revision was saved…</p>
		{:else if uncertain}
			<p>Last confirmed project revision {committed}.</p>
		{:else}
			<p>Saved project revision {committed}.</p>
		{/if}
		{#if notice}
			<p>{notice}</p>
		{/if}
		{#if revision !== committed}
			<p>Project revision {revision} is pending.</p>
		{:else}
			<p>Project revision {revision} has no pending edits.</p>
		{/if}
	</div>
	{#if uncertain}
		<p role="alert">Could not confirm the save: {failure} Your working draft is still open.</p>
		<button type="button" onclick={checkSave} disabled={checking}>Check Save</button>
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
