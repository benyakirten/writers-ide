<script lang="ts">
	import type { Chapter } from './project';
	import type { OutlineProps } from './project-outline.svelte';

	const {
		chapters,
		currentId,
		locked,
		organize,
		canReorder = true,
		canExtendSelection = false,
		organizationLocked = false,
		renaming = false,
		onAction,
	}: OutlineProps = $props();
	const currentIndex = $derived(chapters.findIndex(({ id }) => id === currentId));
	const current = $derived(chapters[currentIndex]);
	let title = $state('');
	const controlsLocked = $derived(locked || organizationLocked);

	function beginRename(chapter: Chapter): void {
		title = chapter.title;
		onAction({ kind: 'begin-rename', id: chapter.id });
	}

	function submitName(event: SubmitEvent, chapter: Chapter): void {
		event.preventDefault();
		onAction({ kind: 'rename', id: chapter.id, title });
	}

	function keepManuscriptSelection(event: MouseEvent): void {
		if (canExtendSelection) {
			event.preventDefault();
		}
	}
</script>

<nav aria-label="Project outline">
	<h2>Project Outline</h2>
	<ol>
		{#each chapters as chapter (chapter.id)}
			<li>
				<button
					type="button"
					aria-current={currentId === chapter.id ? 'true' : undefined}
					disabled={locked || renaming}
					onmousedown={keepManuscriptSelection}
					onclick={(event) =>
						onAction({
							kind: 'navigate',
							id: chapter.id,
							extend: canExtendSelection && event.shiftKey,
						})}>{chapter.title}</button
				>
			</li>
		{/each}
	</ol>
	{#if organize}
		<div class="actions">
			<button
				type="button"
				onclick={() => onAction({ kind: 'add' })}
				disabled={controlsLocked || renaming}>Add Chapter</button
			>
			{#if current}
				<button
					type="button"
					onclick={() => beginRename(current)}
					disabled={controlsLocked || renaming}>Rename Chapter</button
				>
				{#if canReorder}
					<button
						type="button"
						onclick={() => onAction({ kind: 'move', id: current.id, direction: -1 })}
						disabled={controlsLocked || renaming || currentIndex === 0}>Move Up</button
					>
					<button
						type="button"
						onclick={() => onAction({ kind: 'move', id: current.id, direction: 1 })}
						disabled={controlsLocked || renaming || currentIndex === chapters.length - 1}
						>Move Down</button
					>
				{/if}
			{/if}
		</div>
		{#if renaming && current}
			<form onsubmit={(event) => submitName(event, current)}>
				<label>Chapter title <input bind:value={title} required /></label>
				<div class="actions">
					<button type="submit" disabled={controlsLocked || !title.trim()}>Apply Name</button>
					<button type="button" onclick={() => onAction({ kind: 'cancel-rename' })}
						>Cancel Rename</button
					>
				</div>
			</form>
		{/if}
	{/if}
</nav>

<style>
	nav {
		border-inline-end: 1px solid hsl(var(--border));
		padding-inline-end: 0.75rem;
	}

	h2 {
		font-size: 1.15rem;
		font-weight: bold;
	}

	ol {
		list-style: decimal;
		padding-inline-start: 1.5rem;
	}

	li {
		margin-block: 0.25rem;
	}

	li button {
		text-align: start;
		overflow-wrap: anywhere;
	}

	[aria-current='true'] {
		font-weight: bold;
		background: hsl(var(--accent));
		color: hsl(var(--accent-foreground));
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		margin-block: 0.5rem;
	}

	button,
	input {
		max-width: 100%;
		border: 1px solid hsl(var(--border));
		border-radius: 0.25rem;
		padding: 0.3rem 0.6rem;
	}

	button:disabled {
		opacity: 0.55;
	}

	input {
		display: block;
	}

	@media (max-width: 620px) {
		nav {
			border-inline-end: 0;
			border-block-end: 1px solid hsl(var(--border));
		}
	}
</style>
