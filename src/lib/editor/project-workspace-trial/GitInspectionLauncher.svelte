<script lang="ts">
	import { openGitSample, type GitInspection } from './git-inspection';

	type Props = { ready: (sample: GitInspection) => Promise<void>; editable: boolean };
	const { ready, editable }: Props = $props();
	let opening = $state(false);
	let failure = $state('');

	async function open(): Promise<void> {
		if (opening) {
			return;
		}
		opening = true;
		failure = '';
		try {
			const sample = await openGitSample();
			if (sample) {
				await ready(sample);
			}
		} catch (error) {
			failure = error instanceof Error ? error.message : String(error);
		} finally {
			opening = false;
		}
	}
</script>

<button type="button" onclick={open} disabled={opening}>Open Git Sample</button>
{#if opening}
	<span role="status">Opening a Git sample…</span>
{:else if failure}
	<span role="alert">{failure}</span>
	{#if editable}
		<span
			>Use the read-only Git inspection mode to inspect a generated sample without editing it.</span
		>
	{/if}
{/if}

<style>
	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}
</style>
