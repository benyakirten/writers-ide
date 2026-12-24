<script lang="ts">
	import { openGitCatalog, type GitCatalog } from './git-catalog';

	type Props = { ready: (catalog: GitCatalog) => Promise<void> };
	const { ready }: Props = $props();
	let opening = $state(false);
	let failure = $state('');

	async function open(): Promise<void> {
		if (opening) {
			return;
		}
		opening = true;
		failure = '';
		try {
			const catalog = await openGitCatalog();
			if (catalog) {
				await ready(catalog);
			}
		} catch (error) {
			failure = error instanceof Error ? error.message : String(error);
		} finally {
			opening = false;
		}
	}
</script>

<button type="button" onclick={open} disabled={opening}>Open Git Catalog</button>
{#if opening}
	<span role="status">Opening the Git catalog…</span>
{:else if failure}
	<span role="alert">{failure}</span>
{/if}

<style>
	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}
</style>
