<script lang="ts">
	import type { CommitHistoryProps } from '$lib/editor/local-project/revision-history/commit-history';
	import {
		commitHistoryGraph,
		laneX,
	} from '$lib/editor/local-project/revision-history/commit-history-graph';

	const { access }: CommitHistoryProps = $props();
	const { history, busy } = $derived(access.read());
	const graph = $derived(commitHistoryGraph(history?.revisions ?? []));
	const current = $derived(history?.revisions.find(({ id }) => id === history?.active));

	function visit(id: string): void {
		if (!busy && history?.active !== id) {
			access.visit(id);
		}
	}
</script>

<section aria-label="Commit History">
	{#if !history}
		<p>No project loaded</p>
	{:else}
		{#if current}
			<p>
				Next revision continues from <strong>{current.title} ({current.id.slice(0, 8)})</strong>.
			</p>
		{/if}
		<ol aria-label="Retained revisions" aria-busy={busy} style:--graph-width={`${graph.width}px`}>
			{#each graph.rows as { revision, lane, paths } (revision.id)}
				{@const isCurrent = revision.id === history.active}
				<li data-revision={revision.id} data-parent-revision={revision.parent ?? undefined}>
					<svg
						aria-hidden="true"
						focusable="false"
						viewBox={`0 0 ${graph.width} 20`}
						preserveAspectRatio="none"
					>
						{#each paths as path}
							<path d={path} vector-effect="non-scaling-stroke" />
						{/each}
					</svg>
					<span
						class="dot"
						aria-hidden="true"
						class:current={isCurrent}
						style:--dot-x={`${laneX(lane)}px`}
					></span>
					<div class="revision">
						<button
							type="button"
							aria-current={isCurrent ? 'true' : undefined}
							aria-disabled={busy || isCurrent}
							onclick={() => visit(revision.id)}
						>
							{revision.title} (<code>{revision.id.slice(0, 8)}</code>)
						</button>
						<div class="details">
							{#if isCurrent}<span class="badge">Current</span>{/if}
							{#if revision.id === history.saved}<span class="badge">Saved</span>{/if}
							{#if revision.parent}<span>From <code>{revision.parent.slice(0, 8)}</code></span
								>{:else}<span>Starting revision</span>{/if}
						</div>
					</div>
				</li>
			{/each}
		</ol>
	{/if}
</section>

<style>
	section {
		box-sizing: border-box;
		max-block-size: 100%;
		overflow: auto;
		padding: 0.3rem 0.5rem;
	}
	p {
		margin-block: 0.5rem;
	}
	ol {
		margin: 0;
		padding: 0;
		list-style: none;
		overflow-x: auto;
	}
	li {
		position: relative;
		padding-inline-start: calc(var(--graph-width) + 0.3rem);
		min-inline-size: calc(var(--graph-width) + 6rem);
	}
	svg {
		position: absolute;
		inset-block: 0;
		inset-inline-start: 0;
		width: var(--graph-width);
		height: 100%;
		fill: none;
		stroke: currentColor;
	}
	:dir(rtl) svg {
		transform: scaleX(-1);
	}
	.dot {
		position: absolute;
		inset-block-start: 50%;
		inset-inline-start: calc(var(--dot-x) - 4px);
		margin-block-start: -4px;
		width: 8px;
		height: 8px;
		background: Canvas;
		border: 1px solid currentColor;
		border-radius: 50%;
	}
	.dot.current {
		background: currentColor;
	}
	.revision {
		padding-block: 0.3rem;
		min-width: 0;
	}
	button {
		text-align: start;
		max-inline-size: 100%;
		overflow-wrap: anywhere;
		cursor: pointer;
	}
	button[aria-disabled='true'] {
		cursor: default;
	}
	.details {
		display: flex;
		gap: 0.25rem;
		flex-wrap: wrap;
		font-size: 0.8rem;
	}
	.badge {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding-inline: 0.25rem;
	}
</style>
