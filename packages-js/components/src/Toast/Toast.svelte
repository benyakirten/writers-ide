<script lang="ts">
	import type { Snippet } from 'svelte';
	import { fade } from 'svelte/transition';

	let {
		message,
		remaining = 0,
		controls,
	}: {
		message: string | Snippet;
		remaining?: number;
		controls?: Snippet;
	} = $props();
</script>

<li out:fade|global={{ duration: 200 }}>
	{#if controls}<div class="controls">{@render controls()}</div>{/if}
	{#if remaining > 0}
		<div class="time-remaining" style:--remaining={remaining / 100} aria-hidden="true"></div>
	{/if}
	{#if typeof message === 'string'}{message}{:else}{@render message()}{/if}
</li>

<style>
	li {
		position: relative;
		min-width: 200px;
		width: fit-content;
		max-width: 400px;
		padding: 8px 4px;
		border: 2px solid CanvasText;
		border-radius: 4px;
		background: Canvas;
		color: CanvasText;
	}

	.time-remaining {
		position: absolute;
		top: 0;
		left: 0;
		height: 6px;
		width: 100%;
		transform-origin: left;
		transform: scaleX(var(--remaining));
		background-color: green;
	}

	.controls {
		margin: 2px 0 8px 8px;
		float: right;
	}
</style>
