<script lang="ts">
	type Revision = { id: string; parent: string | null; title: string };
	const {
		revisions,
		active,
		saved,
		busy,
		onVisit,
	}: {
		revisions: Revision[];
		active: string;
		saved: string;
		busy: boolean;
		onVisit: (id: string) => void;
	} = $props();

	function groupRevisions(items: Revision[]) {
		const byId = new Map(items.map((revision) => [revision.id, revision]));
		const children = new Map<string, Revision[]>();
		const roots: Revision[] = [];
		for (const revision of items) {
			const parent = revision.parent;
			if (!parent || !byId.has(parent)) {
				roots.push(revision);
				continue;
			}
			let siblings = children.get(parent);
			if (!siblings) {
				siblings = [];
				children.set(parent, siblings);
			}
			siblings.push(revision);
		}
		return { roots, children, byId };
	}

	const tree = $derived(groupRevisions(revisions));
	const nextParent = $derived(tree.byId.get(active));
</script>

{#snippet node(revision: Revision)}
	{@const children = tree.children.get(revision.id) ?? []}
	<li data-revision={revision.id}>
		<div class="row">
			<button
				aria-current={revision.id === active ? 'true' : undefined}
				disabled={busy || revision.id === active}
				onclick={() => onVisit(revision.id)}
			>
				{revision.title} ({revision.id.slice(0, 8)})
			</button>
			{#if revision.id === active}<span class="badge">Current</span>{/if}
			{#if revision.id === saved}<span class="badge">Saved</span>{/if}
			{#if revision.parent === null}<span class="note">Starting revision</span>{/if}
			{#if children.length > 1}<span class="note">{children.length} continuations</span>{/if}
		</div>
		{#if children.length}
			<ul role="list" aria-label={`Continues from ${revision.title} (${revision.id.slice(0, 8)})`}>
				{#each children as child (child.id)}
					{@render node(child)}
				{/each}
			</ul>
		{/if}
	</li>
{/snippet}

<section aria-label="Revision history">
	<p>Each revision appears under the revision it was recorded from.</p>
	{#if nextParent}
		<p>
			Recording now continues from <strong>{nextParent.title} ({nextParent.id.slice(0, 8)})</strong
			>.
		</p>
	{/if}
	<ul class="roots" role="list" aria-label="Retained revisions">
		{#each tree.roots as root (root.id)}
			{@render node(root)}
		{/each}
	</ul>
</section>

<style>
	section {
		max-block-size: 16rem;
		overflow: auto;
	}
	section p {
		margin-block: 0.35rem;
	}
	ul {
		list-style: none;
		margin: 0;
		padding-inline-start: 0.8rem;
		border-inline-start: 1px solid currentColor;
	}
	ul.roots {
		border: none;
		padding-inline-start: 0;
	}
	.row {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 0.3rem;
		padding-block: 0.15rem;
	}
	.badge {
		font-size: 0.8em;
		border: 1px solid currentColor;
		border-radius: 0.25em;
		padding-inline: 0.25em;
	}
	.note {
		font-size: 0.85em;
	}
</style>
