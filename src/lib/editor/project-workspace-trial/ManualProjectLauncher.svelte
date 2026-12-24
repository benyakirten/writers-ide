<script lang="ts">
	import {
		createManualProject,
		openManualProject,
		type DesktopProjectSnapshot,
	} from './desktop-project';

	type Props = { ready: (snapshot: DesktopProjectSnapshot) => Promise<void> };
	const { ready }: Props = $props();
	let choosing = $state(false);
	let errorMessage = $state('');

	async function selectProject(action: 'create' | 'open'): Promise<void> {
		if (choosing) {
			return;
		}
		choosing = true;
		errorMessage = '';
		try {
			const select = action === 'create' ? createManualProject : openManualProject;
			const snapshot = await select();
			if (snapshot) {
				await ready(snapshot);
			}
		} catch (error) {
			errorMessage = error instanceof Error ? error.message : String(error);
		} finally {
			choosing = false;
		}
	}
</script>

<button type="button" disabled={choosing} onclick={() => selectProject('create')}>
	Create Sample Project
</button>
<button type="button" disabled={choosing} onclick={() => selectProject('open')}>
	Open Sample Project
</button>
{#if choosing}
	<span role="status">Waiting for a folder selection…</span>
{:else if errorMessage}
	<span role="alert">{errorMessage}</span>
{/if}

<style>
	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}
</style>
