<script lang="ts">
	import type { Chapter } from './project';
	import type { OutlineAction, OutlineProps } from './project-outline.svelte';

	type ChapterMove = Extract<OutlineAction, { kind: 'move-chapter' }>;
	type ChapterRowDragEvent = DragEvent & { currentTarget: HTMLLIElement };

	const chapterDragType = 'application/x-writers-ide-outline-chapter';

	const {
		chapters,
		currentId,
		locked,
		organize,
		canReorder = true,
		canDrag = false,
		canExtendSelection = false,
		organizationLocked = false,
		renaming = false,
		onAction,
	}: OutlineProps = $props();
	const currentIndex = $derived(chapters.findIndex(({ id }) => id === currentId));
	const current = $derived(chapters[currentIndex]);
	let title = $state('');
	const controlsLocked = $derived(locked || organizationLocked);
	const dragEnabled = $derived(organize && canDrag && !controlsLocked && !renaming);
	let dragSourceId = $state<string>();
	const dragSourceIndex = $derived(chapters.findIndex(({ id }) => id === dragSourceId));
	let dropTarget = $state.raw<{ row: number; slot: number }>();

	$effect(() => {
		const sourceId = dragSourceId;
		if (sourceId !== undefined && (!dragEnabled || !chapters.some(({ id }) => id === sourceId))) {
			clearDrag();
		}
	});

	function clearDrag(): void {
		dragSourceId = undefined;
		dropTarget = undefined;
	}

	function startDrag(event: DragEvent, sourceId: string): void {
		const transfer = event.dataTransfer;
		if (!dragEnabled || !transfer) {
			event.preventDefault();
			return;
		}
		clearDrag();
		transfer.effectAllowed = 'move';
		// Do not supply text or HTML that a prose editor could insert.
		transfer.setData(chapterDragType, sourceId);
		dragSourceId = sourceId;
	}

	function isDropSlot(slot: number): boolean {
		// The positions immediately before and after the source leave its order unchanged.
		return (
			dragEnabled &&
			dragSourceIndex >= 0 &&
			slot !== dragSourceIndex &&
			slot !== dragSourceIndex + 1
		);
	}

	function getPlacement(event: ChapterRowDragEvent): ChapterMove['placement'] {
		const row = event.currentTarget.getBoundingClientRect();
		return event.clientY < row.top + row.height / 2 ? 'before' : 'after';
	}

	function dragOverRow(event: ChapterRowDragEvent, row: number): void {
		const transfer = event.dataTransfer;
		const slot = row + (getPlacement(event) === 'after' ? 1 : 0);
		if (!transfer?.types.includes(chapterDragType) || !isDropSlot(slot)) {
			dropTarget = undefined;
			return;
		}
		event.preventDefault();
		transfer.dropEffect = 'move';
		if (dropTarget?.row !== row || dropTarget.slot !== slot) {
			dropTarget = { row, slot };
		}
	}

	function leaveRow(event: ChapterRowDragEvent, row: number): void {
		if (dropTarget?.row !== row) {
			return;
		}
		const next = event.relatedTarget;
		if (!(next instanceof Node) || !event.currentTarget.contains(next)) {
			dropTarget = undefined;
		}
	}

	function dropOnRow(event: ChapterRowDragEvent, row: number, destinationId: string): void {
		const sourceId = dragSourceId;
		const transfer = event.dataTransfer;
		const placement = getPlacement(event);
		const slot = row + (placement === 'after' ? 1 : 0);
		if (
			sourceId === undefined ||
			!isDropSlot(slot) ||
			transfer?.getData(chapterDragType) !== sourceId
		) {
			return;
		}
		event.preventDefault();
		clearDrag();
		onAction({ kind: 'move-chapter', sourceId, destinationId, placement });
	}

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
		{#each chapters as chapter, index (chapter.id)}
			<li
				class:with-drop-slots={organize && canDrag}
				data-chapter-id={chapter.id}
				ondragover={(event) => dragOverRow(event, index)}
				ondragleave={(event) => leaveRow(event, index)}
				ondrop={(event) => dropOnRow(event, index, chapter.id)}
			>
				{#if isDropSlot(index)}
					<span
						class="drop-target"
						class:expanded={dropTarget?.slot === index}
						data-drop-slot={index}
						aria-hidden="true"
					></span>
				{/if}
				<div class:draggable-row={organize && canDrag}>
					{#if organize && canDrag}
						<span
							class="drag-handle"
							aria-hidden="true"
							draggable={dragEnabled}
							ondragstart={(event) => startDrag(event, chapter.id)}
							ondragend={clearDrag}
						></span>
					{/if}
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
				</div>
				{#if index === chapters.length - 1 && isDropSlot(index + 1)}
					<span
						class="drop-target end"
						class:expanded={dropTarget?.slot === index + 1}
						data-drop-slot={index + 1}
						aria-hidden="true"
					></span>
				{/if}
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

	.draggable-row {
		display: flex;
		align-items: center;
		gap: 0.25rem;
	}

	.drag-handle {
		padding-inline: 0.25rem;
		user-select: none;
		opacity: 0.55;
	}

	.drag-handle::before {
		content: '⠿';
	}

	.drag-handle[draggable='true'] {
		cursor: grab;
		opacity: 1;
	}

	.with-drop-slots {
		position: relative;
		margin-block: 0;
		padding-block: 1.25rem;
	}

	.drop-target {
		position: absolute;
		inset-inline: 0;
		inset-block-start: 0;
		block-size: 0.5rem;
		box-sizing: border-box;
		border: 1px solid #2563eb;
		border-radius: 0.125rem;
		background-color: rgb(37 99 235 / 22%);
	}

	.drop-target.end {
		inset-block-start: auto;
		inset-block-end: 0;
	}

	.drop-target.expanded {
		block-size: 1.125rem;
		background-color: #2563eb;
	}

	@media (prefers-reduced-motion: no-preference) {
		.drop-target {
			transition:
				block-size 100ms ease-out,
				background-color 100ms ease-out;
		}
	}

	@media (forced-colors: active) {
		.drop-target {
			forced-color-adjust: none;
			border-color: Highlight;
			background-color: Canvas;
		}

		.drop-target.expanded {
			background-color: Highlight;
		}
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
