<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { invoke } from '@tauri-apps/api/core';
	import type { DraftSnapshot } from './simulated-writer';

	type Props = {
		revision: number;
		capture: () => DraftSnapshot;
		prepend: (text: string) => void;
		savedBaseline?: number;
	};
	const { revision, capture, prepend, savedBaseline }: Props = $props();
	const laterHeading = 'B: A: Harbor approach';
	let panel: HTMLElement;
	let pending = $state<number>();
	let acknowledgement = $state<number>();
	const committed = $derived(acknowledgement ?? savedBaseline);
	let message = $state('');

	function check(condition: unknown, detail: string): asserts condition {
		if (!condition) {
			throw new Error(detail);
		}
	}

	async function save(): Promise<number | undefined> {
		check(pending === undefined, 'A trial write is already pending.');
		const snapshot = capture();
		pending = snapshot.revision;
		try {
			const document = JSON.stringify(snapshot.doc.toJSON());
			const saved = await invoke<number>('project_save_trial_write', {
				revision: snapshot.revision,
				document,
			});
			check(saved === snapshot.revision, 'The writer acknowledged a different revision.');
			acknowledgement = saved;
			return saved;
		} catch (error) {
			message = `Desktop save failed: ${String(error)}`;
			return undefined;
		} finally {
			pending = undefined;
		}
	}

	async function waitForPause(signal: AbortSignal): Promise<void> {
		const deadline = performance.now() + 6000;
		while (performance.now() < deadline) {
			signal.throwIfAborted();
			check(pending === 1, 'The first write finished before the native pause.');
			const paused = await invoke<number | null>('project_save_trial_paused');
			if (paused === 1) {
				return;
			}
			await new Promise((resolve) => window.setTimeout(resolve, 20));
		}
		throw new Error('The first write did not reach the native pause.');
	}

	function previewHeading(): string | null | undefined {
		const sample = panel.closest('[aria-label="Sample project"]');
		return sample?.querySelector('[aria-label="Page preview"] h2')?.textContent;
	}

	async function runTrial(signal: AbortSignal): Promise<void> {
		await tick();
		signal.throwIfAborted();
		prepend('A: ');
		check(capture().revision === 1, 'The first paste did not produce revision 1.');
		const first = save();
		await waitForPause(signal);

		const original = document.querySelector<HTMLElement>(
			'.tab .document-viewport .ProseMirror[contenteditable="true"]',
		);
		check(original, 'The original workspace editor is missing.');
		original.focus();
		await tick();
		check(
			document.activeElement === original && previewHeading() == null,
			'The original tab did not activate while the write was paused.',
		);
		prepend('B: ');
		await tick();
		signal.throwIfAborted();
		const newer = capture();
		check(
			newer.revision === 2 && newer.doc.firstChild?.textContent === laterHeading,
			'The draft did not accept the second edit during the pause.',
		);
		check(previewHeading() === laterHeading, 'The live preview did not reflect the second edit.');
		const focused = document.activeElement;
		await invoke('project_save_trial_checkpoint', { stage: 'edited-while-paused' });

		const firstCommit = await first;
		check(firstCommit === 1, message || 'The first save did not acknowledge revision 1.');
		await tick();
		signal.throwIfAborted();
		check(
			capture().doc === newer.doc && document.activeElement === focused,
			'The first commit changed the draft or moved focus.',
		);
		check(
			panel.textContent?.includes('Draft revision 2 is pending.') &&
				previewHeading() === laterHeading,
			'The workspace did not show the newer revision as pending.',
		);
		await invoke('project_save_trial_checkpoint', { stage: 'observed-first-commit' });
		signal.throwIfAborted();

		const secondCommit = await save();
		check(secondCommit === 2, message || 'The second save did not acknowledge revision 2.');
		await tick();
		signal.throwIfAborted();
		check(
			capture().doc === newer.doc &&
				panel.textContent?.includes('Draft revision 2 has no pending edits.'),
			'The second commit did not acknowledge the current revision.',
		);
		prepend('C: ');
		await tick();
		signal.throwIfAborted();
		const unsaved = capture();
		const unsavedHeading = `C: ${laterHeading}`;
		check(
			unsaved.revision === 3 &&
				unsaved.doc.firstChild?.textContent === unsavedHeading &&
				previewHeading() === unsavedHeading &&
				panel.textContent?.includes('Draft revision 3 is pending.'),
			'The final edit was not left pending in the workspace.',
		);
		message = 'Desktop save trial completed. The final edit was not saved.';
		await invoke('project_save_trial_checkpoint', { stage: 'finished' });
	}

	async function runResume(signal: AbortSignal): Promise<void> {
		await tick();
		signal.throwIfAborted();
		const baseline = capture();
		check(
			savedBaseline === 2 &&
				baseline.revision === 2 &&
				baseline.doc.firstChild?.textContent === laterHeading &&
				previewHeading() === laterHeading &&
				panel.textContent?.includes('Draft revision 2 has no pending edits.'),
			'The resumed draft did not start at the last committed revision.',
		);
		await invoke('project_save_trial_checkpoint', { stage: 'resumed' });
		signal.throwIfAborted();

		prepend('D: ');
		await tick();
		signal.throwIfAborted();
		const expected = `D: ${laterHeading}`;
		const edited = capture();
		check(
			edited.revision === 3 &&
				edited.doc.firstChild?.textContent === expected &&
				previewHeading() === expected &&
				panel.textContent?.includes('Draft revision 3 is pending.'),
			'The resumed edit did not advance the saved revision by one.',
		);
		const result = await save();
		await tick();
		signal.throwIfAborted();
		check(
			result === 3 &&
				capture().doc === edited.doc &&
				panel.textContent?.includes('Draft revision 3 has no pending edits.'),
			message || 'The resumed save did not acknowledge revision 3.',
		);
		message = 'Resumed revision saved.';
		await invoke('project_save_trial_checkpoint', { stage: 'resumed-finished' });
	}

	onMount(() => {
		const lifetime = new AbortController();
		const run = savedBaseline === undefined ? runTrial : runResume;
		void run(lifetime.signal).catch((error: unknown) => {
			if (!lifetime.signal.aborted) {
				message = String(error);
				console.error('Desktop save trial failed', error);
			}
		});
		return () => lifetime.abort();
	});
</script>

<section bind:this={panel} aria-label="Desktop save trial">
	<h3>Desktop save trial</h3>
	<p>The harness writes only to its temporary sample folder.</p>
	<p role="status">
		{message}
		{#if pending !== undefined}
			Writing revision {pending}.
		{:else if committed !== undefined}
			Committed revision {committed}.
		{/if}
		{#if committed !== revision}
			Draft revision {revision} is pending.
		{:else}
			Draft revision {revision} has no pending edits.
		{/if}
	</p>
</section>
