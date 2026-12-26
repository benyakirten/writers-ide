<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import type { Node } from 'prosemirror-model';
	import { onMount } from 'svelte';
	import IncrementalManuscriptEditor from '../../../src/lib/editor/local-project/IncrementalManuscriptEditor.svelte';
	import { decodeChapter } from '../../../src/lib/editor/local-project/document';
	import type { Chapter } from '../../../src/lib/editor/local-project/project';
	import { check, nativeManuscriptReader, until } from './native-manuscript-reader';
	import { startProseMirrorUpdateProbe } from './prosemirror-update-probe';

	const {
		count,
		chapterAdd = false,
		paginated = true,
	}: { count: 32 | 64; chapterAdd?: boolean; paginated?: boolean } = $props();
	const catalog = Array.from({ length: 64 }, (_, index) => ({
		id: String(index + 1),
		title: `Chapter ${index + 1}`,
	}));
	const { read, reads, summarize } = nativeManuscriptReader();
	const originals = new Map<string, Node>();
	let manuscript:
		| {
				navigateChapter(id: string, extend: boolean): void;
				addChapterAfter(id: string, chapter: Chapter): void;
		  }
		| undefined = $state();
	let host: HTMLElement;
	let current = $state<string>();
	let reading = $state(true);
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

	async function observeNextFrames(started: number) {
		const stop = startProseMirrorUpdateProbe();
		let firstFrameMs: number;
		let secondFrameMs: number;
		let timings: ReturnType<typeof stop>;
		try {
			await nextFrame();
			firstFrameMs = performance.now() - started;
			await nextFrame();
			secondFrameMs = performance.now() - started;
		} finally {
			timings = stop();
		}
		return {
			firstFrameMs,
			secondFrameMs,
			afterReadyViewMs: timings.documentViewMs + timings.otherViewMs,
			afterReadySamplesMs: timings.updateSamplesMs,
		};
	}

	async function measurePhase(
		label: string,
		action: () => void,
		ready: () => boolean,
		expectedReads: number[] = [],
	) {
		const offset = reads.length;
		const stop = startProseMirrorUpdateProbe();
		const started = performance.now();
		let timings: ReturnType<typeof stop>;
		try {
			action();
			await until(ready, label);
		} finally {
			timings = stop();
		}
		const elapsedMs = performance.now() - started;
		check(timings.updateSamplesMs.modelApply.length > 0, `${label} did not apply a transaction.`);
		check(
			timings.updateSamplesMs.documentView.length > 0,
			`${label} did not update the visible document.`,
		);
		const frames = await observeNextFrames(started);
		return { ...summarize(label, elapsedMs, offset, expectedReads), ...timings, ...frames };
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

	async function addBlank(label: string, after: string, id: string, loaded: number) {
		const blank = { id, title: 'New chapter' };
		const controller = manuscript!;
		const phase = await measurePhase(
			label,
			() => controller.addChapterAfter(after, blank),
			() => current === id,
		);
		const sourceIndex = draft?.outline.findIndex((chapter) => chapter.id === after) ?? -1;
		check(
			sourceIndex >= 0 && draft?.outline[sourceIndex + 1]?.id === id,
			'The blank chapter was not added in the expected position.',
		);
		check(
			draft.bodies.size === loaded + 1 && draft.bodies.get(id)?.textContent === '',
			'The added chapter was not an empty body.',
		);
		return phase;
	}

	async function loadNextSavedChapter(label: string, editor: HTMLElement, number: number) {
		const viewport = editor.closest<HTMLElement>('.viewport');
		check(viewport, 'Could not find the manuscript viewport.');
		const before = current;
		const deltaY = viewport.scrollHeight;
		const phase = await measurePhase(
			label,
			() => {
				viewport.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY }));
			},
			() => reads.at(-1)?.number === number && !reading,
			[number],
		);
		check(current === before, 'Loading the next saved chapter moved the active chapter.');
		const headings = editor.querySelectorAll('h2');
		check(
			headings.length === number && headings[number - 1].textContent === `Chapter ${number}`,
			'The saved chapter did not mount at the end.',
		);
		return phase;
	}

	async function runChapterAdd(editor: HTMLElement) {
		const blankId = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
		const firstBlank = await addBlank('Add blank with 1 loaded', '1', blankId, 1);
		key(editor, 'z', true);
		await until(() => current === '1' && !draft?.bodies.has(blankId), 'Undo first blank chapter');
		const second = await loadNextSavedChapter('Load saved Chapter 2', editor, 2);
		const expectedReads = Array.from({ length: 61 }, (_, index) => index + 3);
		const prepare = await measurePhase(
			'Prepare 63 chapters',
			() => manuscript!.navigateChapter('63', true),
			() => current === '63' && !reading,
			expectedReads,
		);
		const final = await loadNextSavedChapter('Load saved Chapter 64', editor, 64);
		manuscript!.navigateChapter('64', false);
		await until(() => current === '64', 'Chapter 64');
		await nextFrame();
		const finalBlank = await addBlank('Add blank with 64 loaded', '64', blankId, 64);
		return [firstBlank, second, prepare, final, finalBlank];
	}

	function pageGaps(editor: HTMLElement): number {
		return editor.querySelectorAll('[data-stacked-page-gap]').length;
	}

	async function verifyLayout(editor: HTMLElement): Promise<void> {
		if (paginated) {
			await until(() => pageGaps(editor) > 0, 'a measured page gap');
		} else {
			check(pageGaps(editor) === 0, 'The comparison must not insert page gaps when layout is off.');
		}
	}

	async function run(): Promise<void> {
		const strategy = chapterAdd
			? 'chapter-add'
			: `bulk-edit-${count}${paginated ? '' : '-no-layout'}`;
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
			if (chapterAdd) {
				const phases = await runChapterAdd(editor);
				await invoke('manuscript_benchmark_finish', {
					report: { strategy, userAgent: navigator.userAgent, phases, reads },
				});
				return;
			}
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
			await verifyLayout(editor);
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
			const pageGapsAtSecondUndoFrame = pageGaps(editor);
			verifyRestoration(expectedText);
			await verifyLayout(editor);
			const viewport = editor.closest<HTMLElement>('.viewport')!;
			const viewportSize = { width: viewport.clientWidth, height: viewport.clientHeight };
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
					paginated,
					pageGapsAtSecondUndoFrame,
					viewportSize,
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

<main bind:this={host} data-current-chapter={current} data-reading={reading}>
	<h1>Bulk manuscript edit benchmark</h1>
	<IncrementalManuscriptEditor
		bind:this={manuscript}
		{catalog}
		initialId="1"
		{loadBody}
		{paginated}
		onReading={(value) => (reading = value)}
		onCurrentChapter={(id) => (current = id)}
		onEdit={updateDraft}
	/>
</main>
