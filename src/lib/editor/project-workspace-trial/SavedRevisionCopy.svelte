<script lang="ts">
	import { copySavedRevision } from './git-inspection';

	let copying = $state(false);
	let copied = $state(false);
	let failure = $state('');

	async function copy(): Promise<void> {
		if (copying) {
			return;
		}
		copying = true;
		copied = false;
		failure = '';
		try {
			copied = await copySavedRevision();
		} catch (error) {
			failure = error instanceof Error ? error.message : String(error);
		} finally {
			copying = false;
		}
	}
</script>

<button type="button" onclick={copy} disabled={copying}>Copy Saved Revision</button>
<p>The copy goes in a new WIDE Saved Revision folder. The original files stay unchanged.</p>
{#if copying}
	<p role="status">Preparing the saved copy…</p>
{:else if copied}
	<p role="status">Saved revision copied.</p>
{:else if failure}
	<p role="alert">{failure}</p>
{/if}

<style>
	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}
</style>
