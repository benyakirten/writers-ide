<script lang="ts">
	import { copySavedRevision, type GitInspection } from './git-inspection';
	import ReadOnlySampleChapter from './ReadOnlySampleChapter.svelte';
	import SamplePagePreview from './SamplePagePreview.svelte';

	type Props = { id: string; active: boolean; activate: () => void; report: GitInspection };
	const { id, active, activate, report }: Props = $props();
	const labels = {
		changed: 'Different contents',
		missing: 'Missing',
		'not-a-file': 'Not a regular file',
	};
	let copying = $state(false);
	let copied = $state(false);
	let failure = $state('');

	async function copy(): Promise<void> {
		if (copying) {
			return;
		}
		copying = true;
		copied = false;
		failure = '';
		try {
			copied = await copySavedRevision();
		} catch (error) {
			failure = error instanceof Error ? error.message : String(error);
		} finally {
			copying = false;
		}
	}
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
	<button type="button" onclick={copy} disabled={copying}>Copy Saved Revision</button>
	<p>The copy goes in a new WIDE Saved Revision folder. The original files stay unchanged.</p>
	{#if copying}
		<p role="status">Preparing the saved copy…</p>
	{:else if copied}
		<p role="status">Saved revision copied.</p>
	{:else if failure}
		<p role="alert">{failure}</p>
	{/if}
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

	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}
</style>
