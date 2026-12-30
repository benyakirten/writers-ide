<script lang="ts">
	import { onDestroy } from 'svelte';
	import { DropdownMenu } from '@writers-ide/components';
	import type { Chapter } from '../project';
	import type { OutlineAction, OutlinePanelProps } from './project-outline.svelte';

	type ChapterMove = Extract<OutlineAction, { kind: 'move-chapter' }>;
	type ChapterRowDragEvent = DragEvent & { currentTarget: HTMLLIElement };

	const chapterDragType = 'application/x-writers-ide-outline-chapter';

	const {
		renameDraft,
		projectLoaded,
		projectTitle,
		position,
		projectMenu,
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
	}: OutlinePanelProps = $props();
	const currentIndex = $derived(chapters.findIndex(({ id }) => id === currentId));
	const current = $derived(chapters[currentIndex]);

	const controlsLocked = $derived(locked || organizationLocked);
	const dragEnabled = $derived(organize && canDrag && !controlsLocked && !renaming);
	let dragSourceId = $state<string>();
	const dragSourceIndex = $derived(chapters.findIndex(({ id }) => id === dragSourceId));
	let dropSlot = $state<number>();
	let showDropSlots = $state(false);
	let revealFrame = 0;

	$effect(() => {
		const sourceId = dragSourceId;
		if (sourceId !== undefined && (!dragEnabled || !chapters.some(({ id }) => id === sourceId))) {
			clearDrag();
		}
	});

	function cancelReveal(): void {
		if (revealFrame) {
			cancelAnimationFrame(revealFrame);
			revealFrame = 0;
		}
	}

	onDestroy(cancelReveal);

	function clearDrag(): void {
		cancelReveal();
		showDropSlots = false;
		dragSourceId = undefined;
		dropSlot = undefined;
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
		// Let WebKit capture the dragged row before insertion slots move it.
		revealFrame = requestAnimationFrame(() => {
			revealFrame = 0;
			showDropSlots = true;
		});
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

	function slotAtPointer(event: ChapterRowDragEvent, index: number): number {
		const target = event.target;
		if (target instanceof HTMLElement && target.dataset.dropSlot !== undefined) {
			return Number(target.dataset.dropSlot);
		}
		const row = event.currentTarget.querySelector('.draggable-row');
		const bounds = (row ?? event.currentTarget).getBoundingClientRect();
		return event.clientY < bounds.top + bounds.height / 2 ? index : index + 1;
	}

	function dragOverRow(event: ChapterRowDragEvent, index: number): void {
		const transfer = event.dataTransfer;
		const slot = slotAtPointer(event, index);
		if (!transfer?.types.includes(chapterDragType) || !isDropSlot(slot)) {
			dropSlot = undefined;
			return;
		}
		event.preventDefault();
		transfer.dropEffect = 'move';
		dropSlot = slot;
	}

	function leaveOutline(event: DragEvent & { currentTarget: HTMLElement }): void {
		if (dropSlot === undefined) {
			return;
		}
		const next = event.relatedTarget;
		if (next instanceof Node && event.currentTarget.contains(next)) {
			return;
		}
		const bounds = event.currentTarget.getBoundingClientRect();
		if (
			event.clientX < bounds.left ||
			event.clientX >= bounds.right ||
			event.clientY < bounds.top ||
			event.clientY >= bounds.bottom
		) {
			dropSlot = undefined;
		}
	}

	function dropOnRow(event: ChapterRowDragEvent, index: number): void {
		const sourceId = dragSourceId;
		const sourceIndex = dragSourceIndex;
		const transfer = event.dataTransfer;
		const slot = slotAtPointer(event, index);
		if (
			sourceId === undefined ||
			!isDropSlot(slot) ||
			transfer?.getData(chapterDragType) !== sourceId
		) {
			return;
		}
		// Use the chapter inside the moved span, not the unread one on its far side.
		const placement: ChapterMove['placement'] = sourceIndex < slot ? 'after' : 'before';
		const destination = chapters[placement === 'after' ? slot - 1 : slot];
		if (!destination) {
			return;
		}
		event.preventDefault();
		clearDrag();
		onAction({ kind: 'move-chapter', sourceId, destinationId: destination.id, placement });
	}

	function beginRename(chapter: Chapter): void {
		renameDraft.title = chapter.title;
		onAction({ kind: 'begin-rename', id: chapter.id });
	}

	function submitName(event: SubmitEvent, chapter: Chapter): void {
		event.preventDefault();
		onAction({ kind: 'rename', id: chapter.id, title: renameDraft.title });
	}

	function keepManuscriptSelection(event: MouseEvent): void {
		if (canExtendSelection) {
			event.preventDefault();
		}
	}
</script>

<nav aria-label="Project outline" ondragleave={leaveOutline}>
	<header>
		<h2>{projectTitle ?? 'Project Outline'}</h2>
		<DropdownMenu label="Project" groups={projectMenu} />
	</header>
	{#if !projectLoaded}
		<p>No project loaded</p>
	{/if}
	<ol>
		{#each chapters as chapter, index (chapter.id)}
			<li
				data-chapter-id={chapter.id}
				ondragover={(event) => dragOverRow(event, index)}
				ondrop={(event) => dropOnRow(event, index)}
			>
				{#if showDropSlots && isDropSlot(index)}
					<span
						class="drop-target"
						class:expanded={dropSlot === index}
						data-drop-slot={index}
						aria-hidden="true"
					></span>
				{/if}
				<div class:draggable-row={organize && canDrag} class:reading-row={!!projectTitle}>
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
					{#if position?.chapterId === chapter.id}
						<span
							class="reading-progress"
							{@attach (element) => {
								element.scrollIntoView({ block: 'nearest', inline: 'nearest' });
							}}
						>
							<progress
								aria-label={`Reading progress in ${chapter.title}`}
								max={100}
								value={position.percent}
							></progress>
							<span aria-hidden="true">{position.percent}%</span>
						</span>
					{/if}
				</div>
				{#if showDropSlots && index === chapters.length - 1 && isDropSlot(index + 1)}
					<span
						class="drop-target"
						class:expanded={dropSlot === index + 1}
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
				<label>Chapter title <input bind:value={renameDraft.title} required /></label>
				<div class="actions">
					<button type="submit" disabled={controlsLocked || !renameDraft.title.trim()}
						>Apply Name</button
					>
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
		box-sizing: border-box;
		min-inline-size: 0;
		max-block-size: 100%;
		overflow: auto;
		padding: 0.25rem 0.75rem;
	}

	header {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 0.4rem;
	}

	p {
		margin-block: 0.5rem;
	}

	h2 {
		font-size: 1.15rem;
		font-weight: bold;
		overflow-wrap: anywhere;
	}

	ol {
		list-style: decimal;
		padding-inline-start: 1.5rem;
	}

	li {
		margin-block: 0.25rem;
	}

	.reading-row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.25rem;
	}

	.reading-progress {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		font-size: 0.75rem;
		color: hsl(var(--muted-foreground));
	}

	.reading-progress progress {
		inline-size: 2.5rem;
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

	.drop-target {
		display: block;
		block-size: 0.5rem;
		box-sizing: border-box;
		border: 1px solid #2563eb;
		border-radius: 0.125rem;
		background-color: rgb(37 99 235 / 22%);
	}

	.drop-target.expanded {
		block-size: 1.125rem;
		background-color: #2563eb;
	}

	@media (prefers-reduced-motion: no-preference) {
		.drop-target {
			transition:
				block-size 120ms ease-out,
				background-color 120ms ease-out;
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
</style>
