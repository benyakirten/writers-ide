<script lang="ts">
	import type { Snippet } from 'svelte';

	let {
		open,
		label,
		closeLabel,
		onclose,
		children,
	}: {
		open: boolean;
		label: string;
		closeLabel: string;
		onclose: () => void;
		children: Snippet;
	} = $props();
</script>

<dialog {open} aria-label={label}>
	<div class="actions">
		<button type="button" onclick={onclose}>{closeLabel}</button>
	</div>
	<div class="content">{@render children()}</div>
</dialog>

<style>
	dialog[open] {
		display: flex;
		margin: auto;
	}

	.actions {
		display: flex;
		justify-content: flex-end;
	}

	.content {
		flex: 1;
	}
</style>
