<script lang="ts">
	import type { Node } from 'prosemirror-model';
	import { onMount } from 'svelte';
	import type { TabComponentProps } from '../state/tabs/tab-state-registry.svelte';
	import { isGitCatalogEditTrial } from './desktop-mode';
	import {
		readGitCatalogChapter,
		verifyGitCatalog,
		type GitCatalogTabData,
		type GitCatalogVerification,
	} from './git-catalog';
	import { enableGitCatalogEditing, type GitInspectionTabData } from './git-inspection';
	import ReadOnlySampleChapter from './ReadOnlySampleChapter.svelte';
	import SampleProjectTab from './SampleProjectTab.svelte';
	import type { ChapterId } from './sample';

	const { id, tabs, data, ...workspace }: TabComponentProps = $props();
	const allowsEditing = isGitCatalogEditTrial();
	const catalog = $derived((data as GitCatalogTabData | undefined)?.catalog);
	const titles = { 'chapter-five': 'Chapter Five', 'chapter-six': 'Chapter Six' };
	type LoadedChapter = { chapter: ChapterId; doc: Node; readMs: number; responseMs: number };
	let loaded = $state.raw<LoadedChapter>();
	let loading = $state<ChapterId>();
	let failure = $state('');
	let verification = $state.raw<GitCatalogVerification>();
	let verificationFailure = $state('');
	let editData = $state.raw<GitInspectionTabData>();
	let enabling = $state(false);
	let editFailure = $state('');
	const canRequestEditing = $derived(allowsEditing && verification?.outcome.status === 'verified');
	const fileDifferences = {
		changed: 'Different contents',
		missing: 'Missing',
		'not-a-file': 'Not a regular file',
	};

	async function check(commit: string, signal: AbortSignal): Promise<void> {
		try {
			const report = await verifyGitCatalog();
			if (!signal.aborted) {
				if (report.commit !== commit) {
					throw new Error('The check did not match the open saved revision.');
				}
				verification = report;
			}
		} catch (error) {
			if (!signal.aborted) {
				verificationFailure = error instanceof Error ? error.message : String(error);
			}
		}
	}

	onMount(() => {
		const lifetime = new AbortController();
		if (catalog) {
			void check(catalog.commit, lifetime.signal);
		}
		return () => lifetime.abort();
	});

	async function enableEditing(): Promise<void> {
		if (!catalog || !canRequestEditing || enabling) {
			return;
		}
		const pinnedCommit = catalog.commit;
		enabling = true;
		editFailure = '';
		try {
			const gitInspection = await enableGitCatalogEditing();
			if (
				gitInspection.commit !== pinnedCommit ||
				gitInspection.recovery ||
				gitInspection.differences.length > 0
			) {
				throw new Error(
					'The editable sample did not match the open saved revision. Restart the trial.',
				);
			}
			editData = { gitInspection };
		} catch (error) {
			const message = error instanceof Error ? error.message : String(error);
			editFailure = `Could not enable editing: ${message}`;
		} finally {
			enabling = false;
		}
	}

	async function selectChapter(chapter: ChapterId): Promise<void> {
		if (loading) {
			return;
		}
		loading = chapter;
		loaded = undefined;
		failure = '';
		const start = performance.now();
		try {
			const { doc, readMs } = await readGitCatalogChapter(chapter);
			const responseMs = performance.now() - start;
			loaded = { chapter, doc, readMs, responseMs };
		} catch (error) {
			const message = error instanceof Error ? error.message : String(error);
			failure = `Could not load ${titles[chapter]}: ${message}`;
		} finally {
			loading = undefined;
		}
	}
</script>

{#if editData}
	<SampleProjectTab {...workspace} {id} {tabs} data={editData} />
{:else if catalog}
	<section class="catalog" aria-label="Read-only Git catalog">
		<h2>Read-only Git catalog</h2>
		<p>
			Saved commit <code>{catalog.commit}</code>. {allowsEditing
				? 'This project is open read-only.'
				: 'This view stays read-only.'}
		</p>
		<p>Catalog read: {catalog.readMs.toFixed(2)} ms in Rust.</p>
		<ol aria-label="Chapter order">
			{#each catalog.order as chapter (chapter)}
				<li>
					<button
						type="button"
						aria-disabled={loading !== undefined}
						aria-pressed={loaded?.chapter === chapter}
						onclick={() => selectChapter(chapter)}>{titles[chapter]}</button
					>
				</li>
			{/each}
		</ol>
		<section class="verification" aria-label="Project verification" aria-live="polite">
			{#if verification}
				{@const { outcome } = verification}
				{#if outcome.status === 'verified'}
					<p>
						Verified: the visible files and staging index matched the open revision during the
						check.
					</p>
				{:else if outcome.status === 'differences-found'}
					<p>Differences found.</p>
					<ul>
						{#each outcome.files as file (file.path)}
							<li><code>{file.path}</code> — {fileDifferences[file.kind]}</li>
						{/each}
						{#if !outcome.indexMatches}
							<li>
								The staging index does not match the open revision or uses an unsupported format.
							</li>
						{/if}
					</ul>
				{:else}
					<p>Check interrupted: {outcome.reason}</p>
				{/if}
				<p>Verification: {verification.elapsedMs.toFixed(2)} ms in Rust.</p>
			{:else if verificationFailure}
				<p>Check interrupted: {verificationFailure}</p>
			{:else}
				<p>Checking the visible files and staging index…</p>
			{/if}
		</section>
		{#if canRequestEditing}
			<section aria-label="Editing access">
				<button type="button" onclick={enableEditing} disabled={enabling}>Enable Editing</button>
				{#if enabling}
					<p role="status">Rechecking the saved revision before editing…</p>
				{:else if editFailure}
					<p role="alert">{editFailure}</p>
				{/if}
			</section>
		{/if}
		{#if loading}
			<p role="status">Loading {titles[loading]}…</p>
		{:else if failure}
			<p role="alert">{failure}</p>
		{:else if loaded}
			<p>
				Chapter read: {loaded.readMs.toFixed(2)} ms in Rust. Response and decode: {loaded.responseMs.toFixed(
					2,
				)} ms.
			</p>
			{#key loaded}
				<ReadOnlySampleChapter
					doc={loaded.doc}
					label={`Saved ${titles[loaded.chapter]}`}
					activate={() => tabs.activate(id)}
				/>
			{/key}
		{:else}
			<p>Select a chapter to load its saved text.</p>
		{/if}
	</section>
{/if}

<style>
	.catalog {
		display: grid;
		gap: 0.5rem;
		padding: 1rem;
	}

	.verification ul {
		list-style: disc;
		padding-inline-start: 1.5rem;
	}

	ol {
		list-style: decimal;
		padding-inline-start: 1.5rem;
	}

	button {
		border: 1px solid currentColor;
		border-radius: 0.25rem;
		padding: 0.25rem 0.75rem;
	}

	button[aria-disabled='true'] {
		opacity: 0.6;
	}

	code {
		overflow-wrap: anywhere;
	}
</style>
