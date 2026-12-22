<script lang="ts">
	import type { GitInspection } from './git-inspection';
	import ReadOnlySampleChapter from './ReadOnlySampleChapter.svelte';
	import SamplePagePreview from './SamplePagePreview.svelte';
	import SavedRevisionCopy from './SavedRevisionCopy.svelte';

	type Props = { id: string; active: boolean; activate: () => void; report: GitInspection };
	const { id, active, activate, report }: Props = $props();
	const labels = {
		changed: 'Different contents',
		missing: 'Missing',
		'not-a-file': 'Not a regular file',
	};
</script>

<section class="inspection" aria-label="Saved Git revision">
	<h3>Saved Git revision</h3>
	<p>Read-only commit <code>{report.commit}</code></p>
	{#if report.differences.length > 0}
		<section aria-label="Visible File Differences">
			<h4>Visible File Differences</h4>
			<p>These files differed when opened. The chapter and preview below show the saved commit.</p>
			<ul>
				{#each report.differences as { path, kind } (path)}
					<li><code>{path}</code> — {labels[kind]}</li>
				{/each}
			</ul>
		</section>
	{:else}
		<p>Visible files match the saved revision.</p>
	{/if}
	<SavedRevisionCopy />
</section>

<ReadOnlySampleChapter doc={report.doc} label="Saved Chapter Five" {activate} />
{#if active}
	<SamplePagePreview {id} doc={report.doc} />
{/if}

<style>
	.inspection > * {
		margin-block-end: 0.5rem;
	}

	code {
		overflow-wrap: anywhere;
	}

	ul {
		list-style: disc;
		padding-inline-start: 1.5rem;
	}
</style>
