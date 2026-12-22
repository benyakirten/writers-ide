<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { invoke } from '@tauri-apps/api/core';
	import {
		displaysOutlineOrder,
		writeDesktopProject,
		type DesktopProjectSnapshot,
	} from './desktop-project';
	import { movedOrder, originalOrder } from './sample';

	type Props = {
		revision: number;
		capture: () => DesktopProjectSnapshot;
		prepend: (text: string) => void;
		savedBaseline?: number;
	};
	const { revision, capture, prepend, savedBaseline }: Props = $props();
	const capturedHeading = 'A: Harbor approach';
	const laterHeading = `B: ${capturedHeading}`;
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
			const saved = await writeDesktopProject(snapshot);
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
			check(pending === 2, 'The first write finished before the native pause.');
			const paused = await invoke<number | null>('project_save_trial_paused');
			if (paused === 2) {
				return;
			}
			await new Promise((resolve) => window.setTimeout(resolve, 20));
		}
		throw new Error('The first write did not reach the native pause.');
	}

	function samplePane(): Element | null {
		return panel.closest('[aria-label="Sample project"]');
	}

	function previewHeading(): string | null | undefined {
		return samplePane()?.querySelector('[aria-label="Page preview"] h2')?.textContent;
	}

	function moveChapterSix(): void {
		const button = samplePane()?.querySelector<HTMLButtonElement>('[data-move-chapter-six]');
		check(button && !button.disabled, 'The outline move control is unavailable.');
		button.click();
	}

	async function runTrial(signal: AbortSignal): Promise<void> {
		await tick();
		signal.throwIfAborted();
		prepend('A: ');
		check(capture().revision === 1, 'The first paste did not produce revision 1.');
		moveChapterSix();
		await tick();
		signal.throwIfAborted();
		const snapshot = capture();
		check(
			snapshot.revision === 2 &&
				snapshot.order === movedOrder &&
				previewHeading() === capturedHeading &&
				displaysOutlineOrder(samplePane(), movedOrder),
			'The chapter edit and outline move were not both ready to save.',
		);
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
		moveChapterSix();
		await tick();
		signal.throwIfAborted();
		const newer = capture();
		check(
			newer.revision === 4 &&
				newer.doc.firstChild?.textContent === laterHeading &&
				newer.order === originalOrder,
			'The workspace did not accept the later text and outline edits during the pause.',
		);
		check(
			previewHeading() === laterHeading && displaysOutlineOrder(samplePane(), originalOrder),
			'The preview and outline did not reflect the later edits.',
		);
		const focused = document.activeElement;
		await invoke('project_save_trial_checkpoint', { stage: 'edited-while-paused' });

		const firstCommit = await first;
		check(firstCommit === 2, message || 'The first save did not acknowledge revision 2.');
		await tick();
		signal.throwIfAborted();
		check(
			capture().doc === newer.doc &&
				capture().order === newer.order &&
				document.activeElement === focused,
			'The commit changed the draft, outline, or focus.',
		);
		check(
			panel.textContent?.includes('Project revision 4 is pending.') &&
				previewHeading() === laterHeading &&
				displaysOutlineOrder(samplePane(), originalOrder),
			'The workspace did not show the newer revision as pending.',
		);
		message = 'Desktop save trial completed. The later text and outline edits were not saved.';
		await invoke('project_save_trial_checkpoint', { stage: 'finished' });
	}

	async function runResume(signal: AbortSignal): Promise<void> {
		await tick();
		signal.throwIfAborted();
		const baseline = capture();
		check(
			savedBaseline === 2 &&
				baseline.revision === 2 &&
				baseline.doc.firstChild?.textContent === capturedHeading &&
				baseline.order === movedOrder &&
				displaysOutlineOrder(samplePane(), movedOrder) &&
				previewHeading() === capturedHeading &&
				panel.textContent?.includes('Project revision 2 has no pending edits.'),
			'The resumed workspace did not restore the committed text and outline order.',
		);
		await invoke('project_save_trial_checkpoint', { stage: 'resumed' });
		signal.throwIfAborted();

		prepend('D: ');
		await tick();
		signal.throwIfAborted();
		const expected = `D: ${capturedHeading}`;
		const edited = capture();
		check(
			edited.revision === 3 &&
				edited.doc.firstChild?.textContent === expected &&
				previewHeading() === expected &&
				panel.textContent?.includes('Project revision 3 is pending.'),
			'The resumed edit did not advance the saved revision by one.',
		);
		const result = await save();
		await tick();
		signal.throwIfAborted();
		check(
			result === 3 &&
				capture().doc === edited.doc &&
				capture().order === movedOrder &&
				displaysOutlineOrder(samplePane(), movedOrder) &&
				panel.textContent?.includes('Project revision 3 has no pending edits.'),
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
			Project revision {revision} is pending.
		{:else}
			Project revision {revision} has no pending edits.
		{/if}
	</p>
</section>
