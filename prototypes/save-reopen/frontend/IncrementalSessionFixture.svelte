<script lang="ts">
	import { baseKeymap } from 'prosemirror-commands';
	import { keymap } from 'prosemirror-keymap';
	import type { Node } from 'prosemirror-model';
	import { EditorState, type Transaction } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import { onMount, tick } from 'svelte';
	import { decodeMarkedContent } from '../../../e2e/fixtures/word-processing/layout-marker-model';
	import { incrementalNative, type IncrementalPort } from './incremental-protocol';
	import { IncrementalSession, type ChapterLoadObservation } from './incremental-session';
	import { runIncrementalLoadBenchmark } from './incremental-load-benchmark';
	import { runIncrementalSessionBenchmark } from './incremental-session-benchmark';
	import { runIncrementalSessionSmoke } from './incremental-session-smoke';
	import { runIncrementalWritingPreviewSmoke } from './incremental-writing-preview-smoke';
	import WritingPagePreview from './WritingPagePreview.svelte';
	import { writingPreviewNodeViews } from './writing-preview-image';
	import 'prosemirror-view/style/prosemirror.css';
	import './style.css';

	const writingPreview = window.__WIDE_INCREMENTAL_WRITING_PREVIEW__ === true;
	let writingDocument = $state.raw<Node>();
	let host: HTMLElement;
	let view: EditorView | undefined;
	let session: IncrementalSession | undefined;
	let acceptingEditorEdit = false;
	let editorEditable = true;
	let navigating = $state(false);
	let live = $state.raw<ReturnType<typeof summarize>>();
	let preview = $state.raw<{ text: string; point: number; readMs: number }>();
	let previewing = $state(false);
	let inspecting = $state(false);
	let pauseNext = $state(false);
	let failNext = $state(false);
	let actionStatus = $state('Opening the catalog and Chapter Five…');
	let saveStatus = $state('');
	let nativeStatus = $state('');
	let inspection = $state('');
	let groupText = $state('The ferry waits until dawn.');
	let noteText = $state('Check the new ferry departure time.');
	const clean = $derived(live?.workingRevision === live?.storedWorkingRevision);

	function summarize(opened: IncrementalSession) {
		return {
			workingRevision: opened.workingRevision,
			storedWorkingRevision: opened.storedWorkingRevision,
			storedRevision: opened.storedRevision,
			storedPoint: opened.storedPoint,
			point: opened.current.point,
			parent: opened.parent,
			chapterSixParent: opened.current.parentId,
			outline: opened.outline,
			note: opened.current.note,
			busy: opened.busy,
			canUndo: opened.canUndo,
			startup: opened.startup,
			lastSave: opened.lastSave,
		};
	}

	function refresh(): void {
		if (!session || !view) {
			return;
		}
		const { doc } = session.current;
		// Save receipts update metadata only. Keep the existing EditorState when the document is unchanged.
		if (!acceptingEditorEdit && view.state.doc !== doc) {
			view.updateState(EditorState.create({ doc, plugins: view.state.plugins }));
		}
		updateEditability();
		if (writingPreview) {
			writingDocument = doc;
		}
		live = summarize(session);
	}

	function dispatchEditorTransaction(transaction: Transaction): void {
		if (!view || !session) {
			return;
		}
		const next = view.state.apply(transaction);
		if (!transaction.docChanged) {
			view.updateState(next);
			return;
		}
		if (navigating) {
			return;
		}
		acceptingEditorEdit = true;
		try {
			session.editChapter(next.doc);
			view.updateState(next);
		} catch (cause) {
			actionStatus = String(cause);
		} finally {
			acceptingEditorEdit = false;
			refresh();
		}
	}

	function group(): void {
		if (!session || navigating || view?.composing) {
			return;
		}
		try {
			session.groupEdit(groupText, noteText);
			actionStatus = 'Staged the chapter edit, note edit and move together.';
		} catch (cause) {
			actionStatus = String(cause);
		}
	}

	function canEdit(): boolean {
		return !navigating && session?.current.point === session?.storedPoint;
	}

	function updateEditability(): void {
		const editable = canEdit();
		if (editable !== editorEditable) {
			editorEditable = editable;
			view?.setProps({ editable: canEdit });
		}
	}

	async function undo(): Promise<void> {
		if (!session?.canUndo || session.busy || navigating || view?.composing) {
			return;
		}
		navigating = true;
		updateEditability();
		try {
			if (await session.undo()) {
				actionStatus = 'Undone in the working draft. Save to update disk.';
			}
		} catch (cause) {
			actionStatus = String(cause);
		} finally {
			navigating = false;
			updateEditability();
		}
	}

	function undoKey(event: KeyboardEvent): void {
		if (
			event.isComposing ||
			event.altKey ||
			event.shiftKey ||
			!(event.metaKey || event.ctrlKey) ||
			event.key.toLowerCase() !== 'z' ||
			event.target instanceof HTMLInputElement
		) {
			return;
		}
		event.preventDefault();
		void undo();
	}

	async function save(): Promise<void> {
		if (!session || session.busy || navigating || view?.composing || clean) {
			return;
		}
		const options = { pause: pauseNext, fail: failNext };
		pauseNext = false;
		failNext = false;
		nativeStatus = '';
		saveStatus = 'Saving a captured revision…';
		try {
			await session.save(options);
			saveStatus =
				session.workingRevision === session.storedWorkingRevision
					? 'Saved.'
					: 'Captured revision saved. Newer edits still need Save.';
		} catch (cause) {
			saveStatus = `Save failed: ${String(cause)}`;
		}
	}

	async function checkPause(): Promise<void> {
		try {
			const { paused } = await incrementalNative.status();
			nativeStatus = paused ? 'Native write paused before commit.' : 'No native pause.';
		} catch (cause) {
			nativeStatus = String(cause);
		}
	}

	async function release(): Promise<void> {
		try {
			await incrementalNative.release();
			nativeStatus = 'Released native write.';
		} catch (cause) {
			nativeStatus = String(cause);
		}
	}

	async function previewOld(observation?: ChapterLoadObservation) {
		if (!session || previewing) {
			return;
		}
		previewing = true;
		let result: Awaited<ReturnType<IncrementalSession['preview']>>;
		let renderStart: number | undefined;
		try {
			result = await session.preview(1, observation);
			const { doc, point, readMs } = result;
			renderStart = observation ? performance.now() : undefined;
			const text = doc.textBetween(0, doc.content.size, '\n');
			preview = { text, point, readMs };
		} catch (cause) {
			actionStatus = String(cause);
			if (observation) {
				throw cause;
			}
			return;
		} finally {
			previewing = false;
		}
		if (renderStart !== undefined) {
			await tick();
			return { ...result, previewTextAndDomFlushInclusiveMs: performance.now() - renderStart };
		}
	}

	async function inspectDisk(itemId?: string): Promise<void> {
		if (inspecting) {
			return;
		}
		inspecting = true;
		try {
			const catalog = await incrementalNative.catalog();
			if (!itemId) {
				inspection = JSON.stringify(catalog, null, 2);
				return;
			}
			const body = await incrementalNative.body(catalog.point, itemId);
			const doc = itemId === 'chapter' ? decodeMarkedContent(body.text) : undefined;
			const text = doc ? doc.textBetween(0, doc.content.size, '\n') : body.text;
			inspection = `Disk point ${catalog.point}, ${itemId} body version ${body.version} (${body.readMs.toFixed(2)} ms)\n${text}`;
		} catch (cause) {
			inspection = String(cause);
		} finally {
			inspecting = false;
		}
	}

	async function inspectWorkingNote(): Promise<void> {
		if (!session || inspecting) {
			return;
		}
		const { note, point } = session.current;
		inspecting = true;
		try {
			const text = note ?? (await incrementalNative.body(point, 'research-1')).text;
			inspection = `Working note (based on point ${point})\n${text}`;
		} catch (cause) {
			inspection = String(cause);
		} finally {
			inspecting = false;
		}
	}

	function reopen(): void {
		if (live && clean && !live.busy && !navigating && !view?.composing) {
			window.location.reload();
		}
	}

	onMount(() => {
		let mounted = true;
		async function openEditor(port: IncrementalPort, observation?: ChapterLoadObservation) {
			const opened = await IncrementalSession.open(port, refresh, observation);
			if (!mounted) {
				return;
			}
			session = opened;
			const config = { doc: opened.current.doc, plugins: [keymap(baseKeymap)] };
			const stateStart = observation ? performance.now() : 0;
			const state = EditorState.create(config);
			const viewStart = observation ? performance.now() : 0;
			view = new EditorView(host, {
				state,
				attributes: { 'aria-label': 'Chapter Five', role: 'textbox', 'aria-multiline': 'true' },
				editable: canEdit,
				dispatchTransaction: dispatchEditorTransaction,
				nodeViews: writingPreview ? writingPreviewNodeViews : undefined,
			});
			const mountedAt = performance.now();
			refresh();
			actionStatus = 'Chapter Five opened. Other bodies are read on request.';
			const editor = { session: opened, view, mountedAt };
			if (!observation) {
				return editor;
			}
			await tick();
			return {
				...editor,
				mountTiming: {
					editorStateMs: viewStart - stateStart,
					editorViewMountMs: mountedAt - viewStart,
					outlineDomFlushInclusiveMs: performance.now() - mountedAt,
				},
			};
		}

		async function start(): Promise<void> {
			const loadProfile = window.__WIDE_INCREMENTAL_LOAD_BENCHMARK__;
			if (loadProfile !== undefined) {
				await runIncrementalLoadBenchmark(loadProfile, openEditor, previewOld);
				return;
			}
			const benchmarkPoints = window.__WIDE_INCREMENTAL_BENCHMARK__;
			if (benchmarkPoints !== undefined) {
				await runIncrementalSessionBenchmark(benchmarkPoints, openEditor);
				return;
			}
			try {
				await openEditor(incrementalNative);
			} catch (cause) {
				actionStatus = String(cause);
			}
			if (mounted && window.__WIDE_FIXTURE_SMOKE__) {
				if (writingPreview) {
					await runIncrementalWritingPreviewSmoke(
						session,
						view,
						actionStatus,
						window.__WIDE_INCREMENTAL_RESTART_PHASE__,
					);
				} else {
					await runIncrementalSessionSmoke(session, view, actionStatus);
				}
			}
		}
		void start();
		return () => {
			mounted = false;
			view?.destroy();
			view = undefined;
		};
	});
</script>

<svelte:window onkeydown={undoKey} />

<h1>Incremental project session</h1>
<p>Generated project only. Save is manual. Chapter Five is editable without pagination.</p>
{#if window.__WIDE_MANUAL_SAMPLE_PROJECT__}
	<p>Save and wait for confirmation before quitting. Closing the window does not save.</p>
{/if}
<p role="status">{actionStatus}</p>
{#if live}
	<p>
		Working revision {live.workingRevision} (based on point {live.point}, parent {live.parent ??
			'none'}). Disk revision {live.storedRevision}, point {live.storedPoint} (saved working revision
		{live.storedWorkingRevision}).
		{clean ? 'No pending edits.' : 'Unsaved changes.'}
	</p>
	{#if live.point !== live.storedPoint}
		<p>Save the selected history point before editing from it.</p>
	{/if}
	<section aria-label="Working project outline">
		<h2>Project outline</h2>
		<ul>
			{#each live.outline.filter((item) => item.parentId === null) as item (item.id)}
				{@const children = live.outline.filter((child) => child.parentId === item.id)}
				<li>
					{item.title}
					{#if children.length}
						<ul>
							{#each children as child (child.id)}<li>{child.title}</li>{/each}
						</ul>
					{/if}
				</li>
			{/each}
		</ul>
	</section>
	<p>
		Chapter Six is in {live.chapterSixParent}. {live.note === undefined
			? 'Note body not loaded.'
			: 'Note edited in this session.'}
	</p>
{/if}
<section class="controls" aria-label="Group and Undo">
	<label>Append to Chapter Five <input bind:value={groupText} /></label>
	<label>Update research note <input bind:value={noteText} /></label>
	<button
		id="incremental-group"
		disabled={!live ||
			live.point !== live.storedPoint ||
			live.chapterSixParent !== 'book-a' ||
			navigating ||
			!groupText.trim() ||
			!noteText.trim()}
		onclick={group}
	>
		Stage both edits and move Chapter Six to Book Two
	</button>
	<button id="incremental-undo" disabled={!live?.canUndo || live.busy || navigating} onclick={undo}
		>Undo</button
	>
</section>
<section class="controls" aria-label="Save controls">
	<button id="incremental-save" disabled={!live || live.busy || clean || navigating} onclick={save}
		>Save</button
	>
	<label
		><input id="incremental-pause" type="checkbox" bind:checked={pauseNext} /> Pause next native write</label
	>
	<label
		><input id="incremental-fail" type="checkbox" bind:checked={failNext} /> Fail next native write</label
	>
	<button disabled={!live?.busy} onclick={checkPause}>Check native pause</button>
	<button disabled={!live?.busy} onclick={release}>Release native write</button>
	<button
		id="incremental-reopen"
		disabled={!live || live.busy || !clean || navigating}
		onclick={reopen}>Reopen fresh editor</button
	>
</section>
<p id="incremental-save-status" role="status">{saveStatus}</p>
<p role="status">{nativeStatus}</p>
<section aria-label="Chapter Five" bind:this={host}></section>
{#if writingDocument}
	<WritingPagePreview doc={writingDocument} />
{/if}
<section aria-label="Read-only inspection">
	<div class="controls">
		<button disabled={!live || previewing} onclick={() => previewOld()}
			>Preview Chapter Five at point 1</button
		>
		<button disabled={!live || inspecting} onclick={() => inspectDisk()}
			>Read active disk catalog</button
		>
		<button disabled={!live || inspecting} onclick={() => inspectDisk('chapter')}
			>Read disk Chapter Five</button
		>
		<button disabled={!live || inspecting} onclick={() => inspectDisk('research-1')}
			>Read disk note</button
		>
		<button disabled={!live || inspecting} onclick={inspectWorkingNote}>Read working note</button>
	</div>
	{#if preview}
		<h2>Chapter Five at point {preview.point}</h2>
		<p>Read time: {preview.readMs.toFixed(2)} ms</p>
		<pre>{preview.text}</pre>
	{/if}
	<pre aria-live="polite">{inspection}</pre>
</section>
{#if live}
	<details>
		<summary>Startup and save measurements</summary>
		<pre>{JSON.stringify({ startup: live.startup, lastSave: live.lastSave }, null, 2)}</pre>
	</details>
{/if}
