<script lang="ts">
	import {
		createEditableCopyWithoutHistory,
		recoverEditableProject,
		type GitInspection,
	} from './git-inspection';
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
	const lockLabels = {
		branch: 'Branch lock',
		index: 'Staging index lock',
	};
	type RecoveryKind = 'preserve' | 'fresh';
	let pending = $state<RecoveryKind>();
	let recovered = $state<RecoveryKind>();
	let recoveryFailure = $state('');
	let confirmation = $state<HTMLDialogElement>();

	async function recover(kind: RecoveryKind): Promise<void> {
		if (pending) {
			return;
		}
		pending = kind;
		recovered = undefined;
		recoveryFailure = '';
		try {
			const request = kind === 'fresh' ? createEditableCopyWithoutHistory : recoverEditableProject;
			const created = await request();
			if (created) {
				recovered = kind;
			}
		} catch (error) {
			const message = error instanceof Error ? error.message : String(error);
			const action = kind === 'fresh' ? 'create an editable copy' : 'recover an editable project';
			recoveryFailure = `Could not ${action}: ${message}`;
		} finally {
			pending = undefined;
		}
	}

	function confirmFreshHistory(): void {
		confirmation?.close();
		void recover('fresh');
	}
</script>

<section class="inspection" aria-label="Saved Git revision">
	<h3>Saved Git revision</h3>
	{#if report.recovery}
		<p>The saved commit <code>{report.commit}</code> is readable.</p>
		<p>This sample is open read-only. You can view the saved revision but cannot edit it here.</p>
	{:else}
		<p>Read-only commit <code>{report.commit}</code></p>
	{/if}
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
	{#if report.recovery}
		<section aria-label="Git locks at open">
			<h4>Git locks at open</h4>
			{#if report.recovery.locks.length > 0}
				<ul>
					{#each report.recovery.locks as lock (lock)}
						<li>{lockLabels[lock]}</li>
					{/each}
				</ul>
				<p>A lock may belong to an active or interrupted write. The app leaves it in place.</p>
			{:else}
				<p>No Git locks were found when this sample was opened.</p>
			{/if}
		</section>
		<p>
			The copy contains only files from the saved revision. It does not include Git history or
			unsaved edits.
		</p>
	{/if}
	<SavedRevisionCopy />
	{#if report.recovery}
		<section class="editable-recovery" aria-label="Editable project recovery">
			<button type="button" onclick={() => recover('preserve')} disabled={Boolean(pending)}>
				Recover Editable Project
			</button>
			<p>
				The new project preserves the Git history reachable from the saved <code>main</code>
				branch. It does not include unsaved changes. The original project stays unchanged.
			</p>
			<button type="button" onclick={() => confirmation?.showModal()} disabled={Boolean(pending)}>
				Create Editable Copy Without History
			</button>
			<dialog
				bind:this={confirmation}
				aria-label="Create Editable Copy Without History"
				aria-describedby={`${id}-fresh-history-description`}
			>
				<p id={`${id}-fresh-history-description`}>
					The copy starts with the saved revision shown here. Earlier revisions stay in the original
					project and will not be available in the copy.
				</p>
				<button type="button" onclick={() => confirmation?.close()}>Cancel</button>
				<button type="button" onclick={confirmFreshHistory}>Choose Destination</button>
			</dialog>
			{#if pending === 'preserve'}
				<p role="status">Preparing editable recovery…</p>
			{:else if pending === 'fresh'}
				<p role="status">Preparing editable copy…</p>
			{:else if recovered === 'preserve'}
				<div role="status">
					<p>Editable recovery project created.</p>
					<p>Restart the trial and select <strong>WIDE Recovered Project</strong>.</p>
				</div>
			{:else if recovered === 'fresh'}
				<div role="status">
					<p>Editable copy without history created.</p>
					<p>Restart the trial and select <strong>WIDE Fresh History Project</strong>.</p>
				</div>
			{:else if recoveryFailure}
				<p role="alert">{recoveryFailure}</p>
			{/if}
		</section>
	{/if}
</section>

<ReadOnlySampleChapter doc={report.doc} label="Saved Chapter Five" {activate} />
{#if active}
	<SamplePagePreview {id} doc={report.doc} />
{/if}

<style>
	.inspection > *,
	.editable-recovery > * {
		margin-block-end: 0.5rem;
	}

	.editable-recovery button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}

	dialog {
		max-width: min(28rem, calc(100vw - 2rem));
		padding: 1.5rem;
		border: 1px solid currentColor;
		border-radius: 0.5rem;
	}

	dialog::backdrop {
		background: rgb(0 0 0 / 45%);
	}

	dialog p {
		margin-block-end: 1rem;
	}

	code {
		overflow-wrap: anywhere;
	}

	ul {
		list-style: disc;
		padding-inline-start: 1.5rem;
	}
</style>
