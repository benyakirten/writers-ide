<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { invoke } from '@tauri-apps/api/core';
	import ReadOnlySampleChapter from './ReadOnlySampleChapter.svelte';
	import {
		displaysOutlineOrder,
		loadDesktopProject,
		type DesktopProjectSnapshot,
	} from './desktop-project';
	import { movedOrder, type ChapterOrder } from './sample';
	import SamplePagePreview from './SamplePagePreview.svelte';

	type Props = {
		id: string;
		active: boolean;
		activate: () => void;
		restoreOutline: (order: ChapterOrder) => void;
	};
	const { id, active, activate, restoreOutline }: Props = $props();
	let loaded = $state.raw<DesktopProjectSnapshot>();
	let errorMessage = $state('');
	let panel: HTMLElement;

	function verifyReopenedViews(): void {
		const expectedHeading = 'D: A: Harbor approach';
		const sample = panel.closest('[aria-label="Sample project"]');
		const authored = sample?.querySelector('[aria-label="Authored chapter"] .ProseMirror');
		const preview = sample?.querySelector('[aria-label="Page preview"] .ProseMirror');
		const pages = preview?.querySelectorAll('.prosemirror-page');
		const hasExpectedDraft =
			authored?.getAttribute('contenteditable') === 'false' &&
			authored.querySelector('h2')?.textContent === expectedHeading &&
			authored.querySelector('hr[data-authored-page-break]') !== null;
		const hasExpectedPreview =
			preview?.getAttribute('contenteditable') === 'false' &&
			pages?.length === 2 &&
			pages[0].querySelector('h2')?.textContent === expectedHeading &&
			pages[0].lastElementChild?.matches('.prosemirror-page-end') &&
			pages[1].textContent?.includes('The next passage starts here.');
		if (!hasExpectedDraft || !hasExpectedPreview || !displaysOutlineOrder(sample, movedOrder)) {
			throw new Error(
				'The read-only workspace did not display the saved text, break, and outline.',
			);
		}
	}

	async function reopen(signal: AbortSignal): Promise<void> {
		try {
			const snapshot = await loadDesktopProject(3);
			signal.throwIfAborted();
			restoreOutline(snapshot.order);
			loaded = snapshot;
		} catch (error) {
			if (signal.aborted) {
				return;
			}
			errorMessage = 'Could not reopen the saved sample chapter.';
			console.error('Desktop reopen refused the saved chapter', error);
			await tick();
			signal.throwIfAborted();
			const sample = panel.closest('[aria-label="Sample project"]');
			if (
				!panel.querySelector('[role="alert"]') ||
				sample?.querySelector('.ProseMirror, [data-chapter-id]')
			) {
				throw new Error('The workspace did not refuse the saved project without a fallback.');
			}
			await invoke('project_save_trial_checkpoint', { stage: 'reopen-refused' });
			return;
		}

		await tick();
		signal.throwIfAborted();
		verifyReopenedViews();
		await invoke('project_save_trial_checkpoint', { stage: 'reopened' });
	}

	onMount(() => {
		const lifetime = new AbortController();
		void reopen(lifetime.signal).catch((error: unknown) => {
			if (!lifetime.signal.aborted) {
				errorMessage = 'Could not verify the reopened sample chapter.';
				console.error('Desktop reopen trial failed', error);
			}
		});
		return () => lifetime.abort();
	});
</script>

<section bind:this={panel} aria-label="Desktop reopen trial">
	<h3>Desktop reopen trial</h3>
	{#if errorMessage}
		<p role="alert">{errorMessage}</p>
	{:else if loaded}
		<p role="status">Reopened saved revision {loaded.revision} (read-only).</p>
	{:else}
		<p role="status">Opening the saved sample chapter…</p>
	{/if}
</section>

{#if loaded}
	<ReadOnlySampleChapter doc={loaded.doc} label="Reopened Chapter Five" {activate} />
	{#if active}
		<SamplePagePreview {id} doc={loaded.doc} />
	{/if}
{/if}
