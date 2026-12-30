<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { onMount } from 'svelte';
	import type { Node } from 'prosemirror-model';
	import { TextSelection } from 'prosemirror-state';
	import type { EditorView } from 'prosemirror-view';
	import 'prosemirror-view/style/prosemirror.css';
	import Paginator from '$lib/components/pagination/Paginator.svelte';
	import { PageQueue } from '$lib/components/pagination/queue.svelte';
	import { createPreviewState, decodeChapter } from '$lib/editor/local-project/document';
	import Editors from '$lib/editor/prosemirror/prose-mirror-editor.svelte';
	import { createView } from '$lib/editor/prosemirror/view/editor';
	import { PageObserver } from '$lib/editor/state/pagination/page-observer.svelte';
	import { check } from './native-manuscript-reader';

	const { store }: { store?: 'git' | 'sqlite' } = $props();
	const strategy = $derived(store ? `history-${store}` : 'branching-undo');
	const mountedChapters = $derived(store ? 8 : 1);
	const pages = new Map<number, Node>();
	const viewKey = 'branching-undo-chapter';
	const selectedWord = 'lantern';
	function frame(): Promise<number> {
		return new Promise((resolve, reject) => {
			const request = requestAnimationFrame((timestamp) => {
				clearTimeout(timeout);
				resolve(timestamp);
			});
			const timeout = window.setTimeout(() => {
				cancelAnimationFrame(request);
				reject(
					new Error(
						'No animation frame arrived. Run with the macOS desktop unlocked and the benchmark window visible.',
					),
				);
			}, 2_000);
		});
	}
	type Operation = 'open' | 'editB' | 'undo' | 'editC' | 'visitB' | 'save' | 'reopen' | 'visitC';
	type Revision = {
		commit: string;
		catalog: string | null;
		document: string | null;
		nativeMs: number;
	};
	type Update = { chapter: number; body: string };
	type Comparison = Omit<Revision, 'document'> & { updates: Update[] };
	let mount: HTMLDivElement;
	let viewport: HTMLDivElement;
	let disposeView: (() => void) | undefined;

	function closeView(): void {
		disposeView?.();
		disposeView = undefined;
	}

	function restoreSelection(view: EditorView): void {
		const { doc } = view.state;
		const heading = doc.firstChild!.firstChild!;
		const paragraph = doc.firstChild!.child(1);
		const offset = paragraph.textContent.indexOf(selectedWord);
		check(paragraph.type.name === 'paragraph' && offset >= 0, 'Missing authored selection target.');
		const from = heading.nodeSize + 2 + offset;
		const selection = TextSelection.create(doc, from, from + selectedWord.length);
		view.dispatch(view.state.tr.setSelection(selection));
		view.focus();
	}

	function settled(viewId: string): boolean {
		const observer = PageObserver.map[viewId];
		return (
			!!observer &&
			observer.paginatedTo >= 2 &&
			observer.paginatedTo >= PageObserver.target(observer) &&
			!PageQueue.jobs.some((job) => job.viewId === viewId)
		);
	}

	function verifyView(view: EditorView, draft: Node, title: string, alternate: string): void {
		const { doc, selection } = view.state;
		const firstPage = doc.firstChild!;
		const secondPage = doc.child(1);
		check(firstPage.firstChild?.textContent === title, `Expected heading ${title}.`);
		check(firstPage.lastChild?.type.name === 'pageEnd', 'Explicit break did not end the page.');
		check(
			secondPage.firstChild?.textContent.startsWith('Chapter 1 paragraph 2:'),
			'Text after the explicit break did not start the next page.',
		);
		check(view.dom.children.length === doc.childCount, 'The mounted pages do not match the model.');
		check(doc.textContent === draft.textContent, 'Pagination changed the chapter text.');
		if (store) {
			const headings: string[] = [];
			doc.descendants((node) => {
				if (node.type.name === 'heading') {
					headings.push(node.textContent);
				}
			});
			const expected = Array.from({ length: mountedChapters }, (_, chapter) => {
				const changed =
					(alternate === 'B' && chapter < 2) || (alternate === 'C' && chapter >= 2 && chapter < 4);
				return `Chapter ${chapter + 1}${changed ? ` ${alternate}` : ''}`;
			});
			check(
				headings.join('|') === expected.join('|'),
				'The loaded chapter headings do not match the restored revision.',
			);
		}
		const selected = doc.textBetween(selection.from, selection.to);
		check(selected === selectedWord, 'The restored model selection did not survive layout.');
		check(
			window.getSelection()?.toString() === selectedWord,
			'The browser selection was not restored.',
		);
		check(
			view.dom.querySelector('em')?.textContent === draft.firstChild?.child(1).child(1).text,
			'The first italic span changed.',
		);
	}

	async function fetchRevision(operation: Operation): Promise<Comparison> {
		if (store) {
			return invoke('manuscript_benchmark_compare_history', { operation });
		}
		const { document, ...revision } = await invoke<Revision>('manuscript_benchmark_branching', {
			operation,
		});
		const updates = document === null ? [] : [{ chapter: 0, body: document }];
		return { ...revision, updates };
	}

	function buildDocument(updates: Update[]): Node {
		for (const { chapter, body } of updates) {
			const draft = decodeChapter(body);
			const { doc } = createPreviewState(draft);
			pages.set(chapter, doc.firstChild!);
		}
		const loaded = Array.from({ length: mountedChapters }, (_, chapter) => {
			const page = pages.get(chapter);
			check(page, `Missing body for Chapter ${chapter + 1}.`);
			return page;
		});
		const schema = loaded[0].type.schema;
		return schema.topNodeType.createChecked(null, loaded);
	}

	async function probeInput(view: EditorView, started: number): Promise<number> {
		let reachedEditor = false;
		view.setProps({
			handleKeyDown: (_, event) => {
				if (event.key !== 'F9') {
					return false;
				}
				reachedEditor = true;
				return true;
			},
		});
		await new Promise<void>((resolve) => setTimeout(resolve, 0));
		view.dom.dispatchEvent(
			new KeyboardEvent('keydown', { key: 'F9', bubbles: true, cancelable: true }),
		);
		const elapsedMs = performance.now() - started;
		check(reachedEditor, 'The remounted editor did not handle the synthetic key.');
		return elapsedMs;
	}

	async function phase(label: string, operation: Operation, title?: string) {
		let previousFrame = await frame();
		let maxFrameGapMs = 0;
		let request = requestAnimationFrame(observeFrame);
		function observeFrame(timestamp: number): void {
			maxFrameGapMs = Math.max(maxFrameGapMs, timestamp - previousFrame);
			previousFrame = timestamp;
			request = requestAnimationFrame(observeFrame);
		}
		try {
			return await measure(label, operation, () => maxFrameGapMs, title);
		} finally {
			cancelAnimationFrame(request);
		}
	}

	async function measure(
		label: string,
		operation: Operation,
		frameGap: () => number,
		title?: string,
	) {
		const started = performance.now();
		if (operation === 'reopen') {
			closeView();
			pages.clear();
		}
		const beforeInvoke = performance.now();
		const revision = await fetchRevision(operation);
		const invokeMs = performance.now() - beforeInvoke;
		if (!title) {
			check(revision.updates.length === 0, 'Save must only publish the current revision.');
			const elapsedMs = performance.now() - started;
			return {
				revision,
				sample: { label, elapsedMs, invokeMs, nativeMs: revision.nativeMs, reads: 0 },
			};
		}
		const beforeDecode = performance.now();
		const doc = buildDocument(revision.updates);
		const decodeMs = performance.now() - beforeDecode;
		const beforeMount = performance.now();
		closeView();
		viewport.scrollTop = 0;
		disposeView = createView(viewKey, title, doc, mount, viewport);
		const entry = Editors.get(viewKey);
		check(entry, 'The original editor view was not registered.');
		const mountMs = performance.now() - beforeMount;
		const beforeSelection = performance.now();
		restoreSelection(entry.view);
		const selectionMs = performance.now() - beforeSelection;
		const afterSelection = performance.now();
		const mountedMs = afterSelection - started;
		const inputProbeMs = store ? await probeInput(entry.view, started) : undefined;
		let readyFrames = 0;
		let readyAt = afterSelection;
		// Give IntersectionObserver a frame to report the viewport for the new view.
		await frame();
		while (readyFrames < 3) {
			await frame();
			if (settled(entry.viewId)) {
				if (readyFrames === 0) {
					readyAt = performance.now();
				}
				readyFrames++;
			} else {
				readyFrames = 0;
			}
			check(performance.now() - started < 5_000, 'Visible pagination did not settle.');
		}
		const elapsedMs = performance.now() - started;
		const readyMs = readyAt - started;
		const paginationMs = readyAt - afterSelection;
		const maxFrameGapMs = frameGap();
		const alternate = title.slice('Chapter 1 '.length);
		const firstTitle = store && alternate === 'C' ? 'Chapter 1' : title;
		verifyView(entry.view, doc, firstTitle, alternate);
		const bodyBytes = revision.updates.reduce(
			(total, { body }) => total + new TextEncoder().encode(body).length,
			0,
		);
		return {
			revision,
			sample: {
				label,
				elapsedMs,
				mountedMs,
				invokeMs,
				nativeMs: revision.nativeMs,
				reads: revision.updates.length,
				bodyBytes,
				inputProbeMs,
				decodeMs,
				mountMs,
				selectionMs,
				paginationMs,
				maxFrameGapMs,
				readyMs,
			},
		};
	}

	async function run(): Promise<void> {
		try {
			await document.fonts.ready;
			const a = await phase('Open A', 'open', 'Chapter 1');
			const b = await phase('Write B', 'editB', 'Chapter 1 B');
			const undo = await phase('Undo B → A', 'undo', 'Chapter 1');
			const c = await phase('Write C', 'editC', 'Chapter 1 C');
			const back = await phase('Return to B', 'visitB', 'Chapter 1 B');
			const save = await phase('Mark B saved', 'save');
			const reopen = await phase('Close and reopen B', 'reopen', 'Chapter 1 B');
			const revisitC = await phase('Switch B → C', 'visitC', 'Chapter 1 C');
			const revisitA = await phase('Return C → A', 'undo', 'Chapter 1');
			const revisitB = await phase('Return A → B', 'visitB', 'Chapter 1 B');
			check(
				undo.revision.commit === a.revision.commit &&
					revisitA.revision.commit === a.revision.commit,
				'B and C must share A as their parent.',
			);
			check(
				[back, save, reopen, revisitB].every(
					({ revision }) => revision.commit === b.revision.commit,
				),
				'The saved revision and revisits must point to B.',
			);
			check(
				revisitC.revision.commit === c.revision.commit && b.revision.commit !== c.revision.commit,
				'C must remain a separate retained alternate.',
			);
			check(
				a.revision.catalog &&
					JSON.parse(a.revision.catalog).length === 64 &&
					a.revision.catalog === reopen.revision.catalog,
				'Reopen did not read the saved project catalog.',
			);
			const phases = [a, b, undo, c, back, save, reopen, revisitC, revisitA, revisitB].map(
				({ sample }) => sample,
			);
			const footprint = store ? await invoke('manuscript_benchmark_history_footprint') : undefined;
			await invoke('manuscript_benchmark_finish', {
				report: { strategy, phases, footprint, mountedChapters, userAgent: navigator.userAgent },
			});
		} catch (error) {
			const detail = error instanceof Error ? error.message : String(error);
			await invoke('manuscript_benchmark_finish', { report: { strategy, error: detail } });
		}
	}

	onMount(() => {
		void run();
		return closeView;
	});
</script>

<Paginator />
<div class="viewport" bind:this={viewport}>
	<div bind:this={mount}></div>
</div>

<style>
	.viewport {
		height: 620px;
		overflow: auto;
	}
	.viewport :global(.ProseMirror) {
		font: 16px / 20px monospace;
	}
	.viewport :global(.prosemirror-page) {
		box-sizing: border-box;
		width: 680px;
		height: 500px;
		padding: 24px;
		margin: 0 auto 16px;
		border: 1px solid;
	}
	.viewport :global(.prosemirror-page > p),
	.viewport :global(.prosemirror-page > h2) {
		margin: 0;
	}
</style>
