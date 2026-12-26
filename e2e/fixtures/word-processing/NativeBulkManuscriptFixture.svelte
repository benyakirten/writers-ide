<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import type { Node } from 'prosemirror-model';
	import { onMount } from 'svelte';
	import IncrementalManuscriptEditor from '../../../src/lib/editor/local-project/IncrementalManuscriptEditor.svelte';
	import { decodeChapter } from '../../../src/lib/editor/local-project/document';
	import type { Chapter } from '../../../src/lib/editor/local-project/project';
	import { check, nativeManuscriptReader, until } from './native-manuscript-reader';

	const { count }: { count: 32 | 64 } = $props();
	const catalog = Array.from({ length: 64 }, (_, index) => ({
		id: String(index + 1),
		title: `Chapter ${index + 1}`,
	}));
	const { read, reads, summarize } = nativeManuscriptReader();
	const originals = new Map<string, Node>();
	let manuscript: { navigateChapter(id: string, extend: boolean): void } | undefined = $state();
	let host: HTMLElement;
	let current: string | undefined;
	let reading = true;
	let draftVersion = 0;
	let draft: { outline: readonly Chapter[]; bodies: ReadonlyMap<string, Node> } | undefined;

	async function loadBody({ id }: Chapter): Promise<Node> {
		const body = decodeChapter(await read(Number(id)));
		originals.set(id, body);
		return body;
	}

	function updateDraft(outline: readonly Chapter[], bodies: ReadonlyMap<string, Node>): void {
		draft = { outline, bodies };
		draftVersion++;
	}

	function nextFrame(): Promise<number> {
		return new Promise(requestAnimationFrame);
	}

	async function measurePhase(
		label: string,
		action: () => void,
		ready: () => boolean,
		expectedReads: number[] = [],
	) {
		const offset = reads.length;
		const started = performance.now();
		action();
		await until(ready, label);
		const elapsedMs = performance.now() - started;
		await nextFrame();
		await nextFrame();
		const secondFrameMs = performance.now() - started;
		return { ...summarize(label, elapsedMs, offset, expectedReads), secondFrameMs };
	}

	function key(editor: HTMLElement, key: string, metaKey = false, shiftKey = false): void {
		const event = new KeyboardEvent('keydown', {
			key,
			metaKey,
			shiftKey,
			bubbles: true,
			cancelable: true,
		});
		check(!editor.dispatchEvent(event), `The editor did not handle ${key}.`);
	}

	function selectionText(): string | undefined {
		return window.getSelection()?.getRangeAt(0).cloneContents().textContent ?? undefined;
	}

	function verifyDeletion(): void {
		const live = draft?.outline.map(({ id }) => id);
		const expected = ['1', ...catalog.slice(count).map(({ id }) => id)];
		check(
			live?.join() === expected.join(),
			'Delete did not retire exactly the selected chapter markers.',
		);
		check(
			draft?.bodies.size === 1 && draft.bodies.get('1')?.textContent === '',
			'Delete did not leave one empty opening body.',
		);
	}

	function verifyRestoration(expectedText: string): void {
		check(
			draft?.outline.map(({ id }) => id).join() === catalog.map(({ id }) => id).join(),
			'Undo did not restore the chapter order.',
		);
		check(draft?.bodies.size === count, 'Undo did not restore the loaded chapter bodies.');
		for (const [id, original] of originals) {
			check(
				draft.bodies.get(id)?.eq(original),
				`Undo did not restore text, marks and breaks in Chapter ${id}.`,
			);
		}
		check(selectionText() === expectedText, 'Undo did not restore the selection.');
	}

	async function run(): Promise<void> {
		const strategy = `bulk-edit-${count}`;
		try {
			await until(() => current === '1' && !reading, 'the opening chapter');
			await document.fonts.ready;
			check(
				reads.length === 1 && reads[0].number === 1,
				'The opening path must read only Chapter 1.',
			);
			const editor = host.querySelector<HTMLElement>('[role="textbox"]');
			const heading = editor?.querySelector('h2')?.firstChild;
			check(editor && heading instanceof Text && manuscript, 'The opening editor is not ready.');
			editor.focus();
			window.getSelection()?.collapse(heading, 0);
			await nextFrame();
			const expectedReads = Array.from({ length: count - 1 }, (_, index) => index + 2);
			const target = String(count);
			const select = await measurePhase(
				'Select range',
				() => manuscript!.navigateChapter(target, true),
				() => current === target && !reading,
				expectedReads,
			);
			const expectedText = Array.from(originals.values(), (body) => body.textContent).join('');
			check(
				selectionText() === expectedText,
				'The range did not include exactly the loaded prose.',
			);
			const remove = await measurePhase(
				'Delete',
				() => key(editor, 'Backspace'),
				() => draftVersion === 1,
			);
			verifyDeletion();
			const undo = await measurePhase(
				'Undo',
				() => key(editor, 'z', true),
				() => draftVersion === 2,
			);
			verifyRestoration(expectedText);
			const redo = await measurePhase(
				'Redo',
				() => key(editor, 'z', true, true),
				() => draftVersion === 3,
			);
			verifyDeletion();
			await invoke('manuscript_benchmark_finish', {
				report: {
					strategy,
					selectedChapters: count,
					selectedCharacters: expectedText.length,
					userAgent: navigator.userAgent,
					phases: [select, remove, undo, redo],
					reads,
				},
			});
		} catch (error) {
			const detail = error instanceof Error ? error.message : String(error);
			await invoke('manuscript_benchmark_finish', { report: { strategy, error: detail } });
		}
	}

	onMount(() => void run());
</script>

<main bind:this={host}>
	<h1>Bulk manuscript edit benchmark</h1>
	<IncrementalManuscriptEditor
		bind:this={manuscript}
		{catalog}
		initialId="1"
		{loadBody}
		onReading={(value) => (reading = value)}
		onCurrentChapter={(id) => (current = id)}
		onEdit={updateDraft}
	/>
</main>
