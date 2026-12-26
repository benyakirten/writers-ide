<script lang="ts">
	import type { ElementAction, InsertElementsProps } from './insert-elements.svelte';

	const { locked, onAction }: InsertElementsProps = $props();
	const items: readonly { action: ElementAction; label: string }[] = [
		{ action: 'paragraph', label: 'Paragraph' },
		{ action: 'heading', label: 'Heading' },
		{ action: 'page-break', label: 'Insert Page Break' },
	];
</script>

<div class="tools" role="group" aria-label="Insert Elements">
	{#each items as { action, label } (action)}
		<button
			type="button"
			disabled={locked}
			onmousedown={(event) => event.preventDefault()}
			onclick={() => onAction(action)}>{label}</button
		>
	{/each}
</div>

<style>
	.tools {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		margin-block: 0.5rem;
	}

	button {
		border: 1px solid hsl(var(--border));
		border-radius: 0.25rem;
		padding: 0.3rem 0.6rem;
	}

	button:disabled {
		opacity: 0.55;
	}
</style>
