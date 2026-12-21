<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { invoke } from '@tauri-apps/api/core';
	import type { Node } from 'prosemirror-model';
	import { EditorState } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import { decodeAuthoredChapter } from './draft';
	import SamplePagePreview from './SamplePagePreview.svelte';
	import type { DraftSnapshot } from './simulated-writer';

	type Props = { id: string; active: boolean; activate: () => void };
	const { id, active, activate }: Props = $props();
	let loaded = $state.raw<DraftSnapshot>();
	let errorMessage = $state('');
	let panel: HTMLElement;

	function renderChapter(host: HTMLElement, doc: Node) {
		const view = new EditorView(host, {
			state: EditorState.create({ doc }),
			editable: () => false,
			attributes: { tabindex: '0', 'aria-label': 'Reopened Chapter Five' },
			dispatchTransaction() {},
			handleDOMEvents: {
				focus() {
					activate();
					return false;
				},
			},
		});
		return { destroy: () => view.destroy() };
	}

	function verifyReopenedViews(): void {
		const expectedHeading = 'B: A: Harbor approach';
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
		if (!hasExpectedDraft || !hasExpectedPreview || sample?.textContent?.includes('C: ')) {
			throw new Error('The read-only workspace did not display the saved chapter and page break.');
		}
	}

	async function reopen(signal: AbortSignal): Promise<void> {
		try {
			const result = await invoke<{ revision: number; document: string }>(
				'project_save_trial_load',
			);
			signal.throwIfAborted();
			if (result.revision !== 2 || typeof result.document !== 'string') {
				throw new Error('The saved sample revision is missing or invalid.');
			}
			const doc = decodeAuthoredChapter(result.document);
			loaded = { revision: result.revision, doc };
		} catch (error) {
			if (signal.aborted) {
				return;
			}
			errorMessage = 'Could not reopen the saved sample chapter.';
			console.error('Desktop reopen refused the saved chapter', error);
			await tick();
			signal.throwIfAborted();
			const sample = panel.closest('[aria-label="Sample project"]');
			if (!panel.querySelector('[role="alert"]') || sample?.querySelector('.ProseMirror')) {
				throw new Error('The workspace did not refuse the saved chapter without a fallback.');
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
	<section aria-label="Authored chapter">
		<h3>Authored chapter</h3>
		<div use:renderChapter={loaded.doc}></div>
	</section>
	{#if active}
		<SamplePagePreview {id} doc={loaded.doc} />
	{/if}
{/if}
