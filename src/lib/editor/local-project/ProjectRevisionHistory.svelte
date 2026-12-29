<script lang="ts">
	import { untrack } from 'svelte';
	import { workQueue } from '../state/work-queue.svelte';
	import { buildCommitHistoryGraph, laneX, type HistoryGraph } from './commit-history-graph';
	import type { HistoryDirection, HistoryRevision } from './project';

	const {
		current,
		published,
		revisions,
		locked,
		stepLocked,
		error,
		onToggle,
		onRefresh,
		onMove,
	}: {
		current: string;
		published: string;
		revisions: readonly HistoryRevision[];
		locked: boolean;
		stepLocked: boolean;
		error: string;
		onToggle: (open: boolean) => void;
		onRefresh: () => void;
		onMove: (direction: HistoryDirection) => void;
	} = $props();
	let open = $state(false);
	type GraphRevision = { id: string; parent: string | null };
	let graph = $state.raw<HistoryGraph<GraphRevision>>({ rows: [], width: 14 });
	let taskKey: string | undefined;

	function* layoutHistory(snapshot: readonly HistoryRevision[]) {
		const nodes = snapshot.map(({ commit, parent }) => ({ id: commit, parent }));
		graph = yield* buildCommitHistoryGraph(nodes);
	}

	$effect(() => {
		if (!open) {
			return;
		}
		const snapshot = revisions;
		taskKey ??= `project-history-graph:${crypto.randomUUID()}`;
		const key = taskKey;
		return untrack(() => scheduleGraph(key, snapshot));
	});

	function scheduleGraph(key: string, snapshot: readonly HistoryRevision[]): () => void {
		const release = workQueue.start();
		const task = workQueue.enqueue({
			key,
			label: 'Build the project revision graph',
			priority: 'background',
			create: () => layoutHistory(snapshot),
		});
		return () => {
			task.cancel();
			release();
		};
	}

	function toggle(event: Event & { currentTarget: HTMLDetailsElement }): void {
		open = event.currentTarget.open;
		onToggle(open);
	}
</script>

<div class="history-actions">
	<button type="button" disabled={stepLocked} onclick={() => onMove({ kind: 'undo' })}
		>Undo Revision</button
	>
	<button type="button" disabled={stepLocked} onclick={() => onMove({ kind: 'redo' })}
		>Redo Revision</button
	>
	<details ontoggle={toggle}>
		<summary>Revision History</summary>
		{#if open}
			<section aria-label="Revision history">
				{#if error}
					<p role="alert">{error}</p>
					<button type="button" disabled={locked} onclick={onRefresh}>Retry Revision History</button
					>
				{:else if !graph.rows.length}
					<p>Loading revision history…</p>
				{/if}
				<ol aria-label="Retained revisions" style:--graph-width={`${graph.width}px`}>
					{#each graph.rows as { revision, lane, paths } (revision.id)}
						<li>
							<svg aria-hidden="true" viewBox={`0 0 ${graph.width} 20`} preserveAspectRatio="none">
								{#each paths as path}
									<path d={path} vector-effect="non-scaling-stroke" />
								{/each}
								<circle cx={laneX(lane)} cy="10" r="3" vector-effect="non-scaling-stroke" />
							</svg>
							<button
								type="button"
								title={revision.id}
								aria-current={revision.id === current ? 'true' : undefined}
								disabled={locked || revision.id === current}
								onclick={() => onMove({ kind: 'visit', commit: revision.id })}
								>Visit revision <code>{revision.id.slice(0, 8)}</code></button
							>
							{#if revision.id === current}<strong>Current</strong>{/if}
							{#if revision.id === published}<strong>Published</strong>{/if}
						</li>
					{/each}
				</ol>
			</section>
		{/if}
	</details>
</div>

<style>
	.history-actions {
		display: flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
	section {
		max-block-size: 12rem;
		overflow: auto;
	}
	ol {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		position: relative;
		padding-inline-start: calc(var(--graph-width) + 0.35rem);
		min-block-size: 1.5rem;
	}
	svg {
		position: absolute;
		inset: 0 auto 0 0;
		width: var(--graph-width);
		height: 100%;
		fill: none;
		stroke: currentColor;
	}
	circle {
		fill: Canvas;
	}
	strong {
		margin-inline-start: 0.3rem;
	}
</style>
