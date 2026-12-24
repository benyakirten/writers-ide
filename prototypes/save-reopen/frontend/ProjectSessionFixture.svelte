<script lang="ts">
	import { onMount } from 'svelte';
	import type { Slice } from 'prosemirror-model';
	import { EditorState, TextSelection } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import { projectSelectionToLayout } from '../../../e2e/fixtures/word-processing/authored-project-history';
	import {
		pasteChapter,
		pasteHtml,
		samplePaste,
		sampleReplacementRange,
	} from '../../../e2e/fixtures/word-processing/authored-save-source-sample';
	import {
		decodeMarkedContent,
		encodeMarkedContent,
		markerSchema,
	} from '../../../e2e/fixtures/word-processing/layout-marker-model';
	import { paginateMarkedView } from '../../../e2e/fixtures/word-processing/measured-marker-layout';
	import OfflineShareFixture, { downloadShareCopy } from './OfflineShareFixture.svelte';
	import { ProjectAutosave } from './project-autosave';
	import { ProjectSession, type ChapterPreview } from './project-session';
	import { readShareFile } from './project-share-copy';
	import { native } from './protocol';
	import { runProjectSessionSmoke } from './project-session-smoke';
	import 'prosemirror-view/style/prosemirror.css';
	import './style.css';

	type ShareReview = ReturnType<ProjectSession['reviewShareCopy']>;

	const shareVersions = [
		{ key: 'base', label: 'Base (saved starting point)' },
		{ key: 'current', label: 'Current project chapter' },
		{ key: 'incoming', label: 'Incoming share copy' },
	] as const;
	const shareReviewMessages = {
		ready: 'Ready at the time of review. Apply checks the current project again.',
		unchanged: 'No changes to apply.',
		conflict: 'Chapter Five changed in both versions. The share copy cannot be applied.',
		'dependency-conflict':
			'The linked note conflicts with the project. The share copy cannot be applied.',
	} satisfies Record<ShareReview['status'], string>;

	const pasteMode = window.__WIDE_PROJECT_SESSION_PASTE__ === true;
	const autosave = window.__WIDE_PROJECT_SESSION_AUTOSAVE__ ? new ProjectAutosave(save) : undefined;
	const pasteSeed = pasteMode ? decodeMarkedContent(pasteChapter) : undefined;
	const initialNote = { id: 'research-1', text: 'Check the harbor map.' };
	let host: HTMLElement;
	let view: EditorView | undefined;
	let session: ProjectSession | undefined;
	let projected: ProjectSession['current']['doc'] | undefined;
	let projectedSelection: ProjectSession['current']['selection'] | undefined;
	let layingOut = false;
	let armed = $state(false);
	let pasteArmed = false;
	let status = $state('Opening generated project…');
	let saveStatus = $state('');
	let nativeStatus = $state('');
	let summary = $state('');
	let reopened = $state('');
	let ready = $state(false);
	let busy = $state(false);
	let hasNote = $state(false);
	let noteText = $state('');
	let currentNote = $state('');
	let secondText = $state('');
	let currentSecond = $state('');
	let currentChapterText = $state('');
	let preview = $state.raw<{ id: number; chapter: ChapterPreview }>();
	let shareFile = $state.raw<{ name: string; text: string }>();
	let shareReview = $state.raw<ShareReview>();
	let readingShare = $state(false);
	let shareMessage = $state('');
	const hasDraft = $derived(noteText !== currentNote || secondText !== currentSecond);
	let point = $state(0);
	let pointCount = $state(0);
	let clean = $state(false);
	let canExport = $state(false);
	let pauseNext = $state(false);
	let failNext = $state(false);
	let closeTarget = $state<number>();
	let closeStatus = $state('');
	let needsRetry = $state(false);

	function inspect(): void {
		if (!view || !session) {
			return;
		}
		const { current } = session;
		const { doc, selection } = view.state;
		busy = session.busy;
		point = session.historyPoint;
		pointCount = session.historyCount;
		needsRetry = session.needsRetry;
		clean = current.revision === session.storedRevision && !busy && !needsRetry;
		canExport = session.canExportShareCopy;
		hasNote = current.notes.length > 0;
		const nextNote = current.notes[0]?.text ?? '';
		if (nextNote !== currentNote) {
			currentNote = nextNote;
			noteText = nextNote;
		}
		if (current.secondChapter !== currentSecond) {
			currentSecond = current.secondChapter;
			secondText = currentSecond;
		}
		currentChapterText = previewText(current.doc);
		const pending = current.revision !== session.storedRevision ? ' (newer work pending)' : '';
		const queued = session.pending ? ' (save requested again)' : '';
		saveStatus = `${session.message}${pending}${queued}`;
		summary = JSON.stringify({
			revision: current.revision,
			stored: session.storedRevision,
			authored: encodeMarkedContent(current.doc),
			displayed: encodeMarkedContent(doc),
			secondChapter: current.secondChapter,
			notes: current.notes,
			point,
			undo: session.undoDepth,
			redo: session.redoDepth,
			busy,
			pending: session.pending,
			needsRetry: session.needsRetry,
			selection: { anchor: selection.anchor, head: selection.head },
			pages: doc.childCount,
		});
	}

	function refresh(): void {
		if (session) {
			autosave?.observe(session.autosaveState);
		}
		if (
			view &&
			session &&
			(projected !== session.current.doc || projectedSelection !== session.current.selection)
		) {
			const { doc, selection } = session.current;
			layingOut = true;
			try {
				if (projected !== doc) {
					view.updateState(EditorState.create({ doc }));
					let boundary = 0;
					paginateMarkedView(view, () => {
						boundary++;
						return `session-page-${boundary}`;
					});
				}
				const mapped = projectSelectionToLayout(view.state.doc, doc, selection);
				const restored = TextSelection.create(view.state.doc, mapped.anchor, mapped.head);
				view.dispatch(view.state.tr.setSelection(restored));
				projected = doc;
				projectedSelection = selection;
			} finally {
				layingOut = false;
			}
		}
		inspect();
		checkClose();
	}

	function selectAcrossPage(avoidNote = false): boolean {
		if (!view) {
			return false;
		}
		const { doc } = view.state;
		for (let index = 1; index < doc.childCount; index++) {
			const left = doc.child(index - 1).lastChild;
			const right = doc.child(index).firstChild;
			if (
				left?.type !== markerSchema.nodes.paragraph ||
				right?.attrs.layoutIn == null ||
				left.attrs.layoutOut !== right.attrs.layoutIn
			) {
				continue;
			}
			const seam = doc.resolve(0).posAtIndex(index);
			const from = seam - 2 - Math.min(left.content.size, 4);
			const to = seam + 2 + Math.min(right.content.size, 4);
			if (avoidNote && doc.rangeHasMark(from, to, markerSchema.marks.link)) {
				continue;
			}
			view.dispatch(view.state.tr.setSelection(TextSelection.create(doc, to, from)));
			return true;
		}
		status = 'No supported selection across an automatic page boundary.';
		return false;
	}

	function perform(action: () => void): void {
		try {
			action();
			status = 'Project action handled.';
		} catch (cause) {
			status = String(cause);
		}
	}

	function combine(): void {
		if (view && session && selectAcrossPage()) {
			const { doc, selection } = view.state;
			perform(() => session?.replaceAndAddNote(doc, selection, 'See the harbor note', initialNote));
		}
	}

	function armKeyboard(): void {
		if (!view || !selectAcrossPage(true)) {
			return;
		}
		armed = true;
		cancelClose();
		view.setProps({ editable: () => armed });
		view.focus();
		status = 'Type one printable ASCII character.';
	}

	function disarmKeyboard(): void {
		armed = false;
		view?.setProps({ editable: () => false });
	}

	function onTextInput(editor: EditorView, from: number, to: number, text: string): boolean {
		if (!armed) {
			return false;
		}
		const { doc, selection } = editor.state;
		disarmKeyboard();
		perform(() => {
			if (
				editor.composing ||
				!/^[ -~]$/.test(text) ||
				!(selection instanceof TextSelection) ||
				selection.from !== from ||
				selection.to !== to ||
				from === to
			) {
				throw new Error('Expected a single printable ASCII replacement');
			}
			session?.replaceText(doc, selection, text);
		});
		return true;
	}

	function pasteSample(): void {
		if (
			!view ||
			!session ||
			!pasteSeed ||
			session.historyPoint !== 0 ||
			!session.current.doc.eq(pasteSeed)
		) {
			status = 'The sample paste requires the starting chapter.';
			return;
		}
		const editor = view;
		perform(() => {
			const doc = editor.state.doc;
			const positions = projectSelectionToLayout(doc, pasteSeed, sampleReplacementRange(pasteSeed));
			const selection = TextSelection.create(doc, positions.anchor, positions.head);
			if (selection.$anchor.index(0) === selection.$head.index(0)) {
				throw new Error('Sample paste must cross an automatic page boundary');
			}
			editor.dispatch(editor.state.tr.setSelection(selection));
			pasteArmed = true;
			try {
				if (!editor.pasteHTML(pasteHtml)) {
					throw new Error('The editor did not handle the sample HTML paste');
				}
			} finally {
				pasteArmed = false;
			}
		});
	}

	function onPaste(editor: EditorView, _event: ClipboardEvent, slice: Slice): boolean {
		if (!pasteArmed || !session) {
			return false;
		}
		if (!slice.eq(samplePaste())) {
			throw new Error('Unexpected authored blocks from the sample HTML paste');
		}
		const { doc, selection } = editor.state;
		session.pasteAcrossAdjacentParagraphs(doc, selection, slice);
		return true;
	}

	function save(): void {
		const options = { pause: pauseNext, fail: failNext };
		pauseNext = false;
		failNext = false;
		void session?.save(options);
	}

	async function checkPause(): Promise<void> {
		try {
			nativeStatus = (await native.status()).paused ? 'Native write paused.' : 'No paused write.';
		} catch (cause) {
			nativeStatus = String(cause);
		}
	}

	async function resume(): Promise<void> {
		try {
			await native.release();
			nativeStatus = 'Native write released.';
		} catch (cause) {
			nativeStatus = String(cause);
		}
	}

	async function reopen(): Promise<void> {
		try {
			const fresh = await session?.verifyReopen();
			if (fresh) {
				reopened = JSON.stringify({ ...fresh, doc: encodeMarkedContent(fresh.doc) });
			}
		} catch (cause) {
			reopened = String(cause);
		}
	}

	function previewText(doc: ChapterPreview['doc']): string {
		return doc.textBetween(0, doc.content.size, '\n\n');
	}

	function previewChapter(id: number): void {
		if (session) {
			preview = { id, chapter: session.previewChapter(id) };
		}
	}

	function applyPreview(): void {
		const source = preview;
		if (source) {
			navigateHistory(() => session?.applyChapter(source.id));
		}
	}

	function exportShare(): void {
		if (!session || !canExport || hasDraft || armed) {
			return;
		}
		try {
			const text = session.exportShareCopy();
			downloadShareCopy(text, 'chapter-five-share-copy.json');
			status = 'Chapter Five share copy exported.';
		} catch (cause) {
			status = `Could not export share copy: ${cause}`;
		}
	}

	async function loadReturnedShare(event: Event): Promise<void> {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file) {
			return;
		}
		input.value = '';
		shareFile = undefined;
		shareReview = undefined;
		shareMessage = '';
		readingShare = true;
		try {
			const text = await readShareFile(file);
			shareFile = { name: file.name, text };
		} catch (cause) {
			shareMessage = `Could not read share file: ${cause}`;
		} finally {
			readingShare = false;
		}
	}

	function reviewShare(): void {
		if (!session || !shareFile) {
			return;
		}
		shareReview = undefined;
		try {
			const review = session.reviewShareCopy(shareFile.text);
			shareReview = review;
			shareMessage = shareReviewMessages[review.status];
		} catch (cause) {
			shareMessage = `Could not review share copy: ${cause}`;
		}
	}

	function applyShare(): void {
		if (!session || !shareFile || shareReview?.status !== 'ready' || hasDraft || armed) {
			return;
		}
		shareReview = undefined;
		try {
			const applied = session.applyShareCopy(shareFile.text);
			shareMessage = applied
				? 'Share copy applied. Use Save project to keep the change.'
				: shareReviewMessages.unchanged;
		} catch (cause) {
			shareMessage = `Could not apply share copy: ${cause}. Review the returned copy again.`;
		}
	}

	function updateDraft(field: 'note' | 'chapter', text: string): void {
		if (field === 'note') {
			noteText = text;
		} else {
			secondText = text;
		}
		if (hasDraft) {
			cancelClose();
		}
	}

	function cancelClose(): void {
		if (closeTarget !== undefined) {
			closeTarget = undefined;
			closeStatus = 'Project stayed open because editing resumed. Request close again when ready.';
		}
	}

	function requestClose(): void {
		if (!session || closeTarget !== undefined) {
			return;
		}
		if (armed) {
			closeStatus = 'Finish the armed Chapter Five input before closing.';
			return;
		}
		if (hasDraft) {
			closeStatus = 'Apply or clear the pending Chapter Six or note draft before closing.';
			return;
		}
		closeTarget = session.current.revision;
		closeStatus = `Waiting for revision ${closeTarget} to be saved before closing…`;
		if (
			!session.busy &&
			!session.pending &&
			!session.needsRetry &&
			session.storedRevision === closeTarget
		) {
			checkClose();
			return;
		}
		save();
	}

	function checkClose(): void {
		if (!session || closeTarget === undefined) {
			return;
		}
		if (session.current.revision !== closeTarget || armed || hasDraft) {
			cancelClose();
			return;
		}
		if (session.busy) {
			return;
		}
		if (session.needsRetry) {
			closeTarget = undefined;
			closeStatus = `Project stayed open. ${session.message}`;
			return;
		}
		if (!session.pending && session.storedRevision === closeTarget) {
			closeTarget = undefined;
			window.location.reload();
		}
	}

	function restart(): void {
		if (clean && !armed && !hasDraft) {
			window.location.reload();
		}
	}

	function navigateHistory(action: () => void): void {
		if (hasDraft) {
			status = 'Apply or clear the pending Chapter Six or note edit first.';
			return;
		}
		disarmKeyboard();
		perform(action);
	}

	function onHistoryKey(event: KeyboardEvent): void {
		if (
			event.altKey ||
			!(event.metaKey || event.ctrlKey) ||
			event.key.toLowerCase() !== 'z' ||
			event.target instanceof HTMLTextAreaElement ||
			(event.target instanceof Element && event.target.closest('#detached-share-editor'))
		) {
			return;
		}
		event.preventDefault();
		navigateHistory(() => (event.shiftKey ? session?.redo() : session?.undo()));
	}

	onMount(() => {
		let mounted = true;
		async function start() {
			try {
				const opened = await ProjectSession.open(
					{ read: native.readProject, save: native.save },
					refresh,
				);
				if (!mounted) {
					return;
				}
				session = opened;
				view = new EditorView(host, {
					state: EditorState.create({ doc: opened.current.doc }),
					editable: () => false,
					handleTextInput: onTextInput,
					handlePaste: onPaste,
					dispatchTransaction(transaction) {
						if (!view) {
							return;
						}
						if (transaction.docChanged && !layingOut) {
							status = 'Unsupported native edit. Rebuilding the authored view.';
							disarmKeyboard();
							projected = undefined;
							refresh();
							return;
						}
						view.updateState(view.state.apply(transaction));
						if (!layingOut) {
							inspect();
						}
					},
				});
				refresh();
				ready = true;
				status = 'Generated chapters opened.';
			} catch (cause) {
				status = String(cause);
			}
			if (window.__WIDE_FIXTURE_SMOKE__) {
				await runProjectSessionSmoke(pasteMode ? 'paste' : autosave ? 'autosave' : 'manual');
			}
		}
		void start();
		return () => {
			mounted = false;
			autosave?.dispose();
			view?.destroy();
			view = undefined;
		};
	});
</script>

<svelte:window onkeydown={onHistoryKey} />
<h1>Project session fixture</h1>
<p>
	Two generated chapters and an optional note.
	{autosave ? 'Autosave trial: 1 second idle or 5 seconds of pending edits.' : 'Manual Save only.'}
</p>
<p role="status" id="project-action-status">{status}</p>
<section class="controls" aria-label="Project actions">
	<button id="project-combine" disabled={!ready || hasNote} onclick={combine}
		>Replace and add linked note</button
	>
	<button id="project-keyboard" disabled={!ready} onclick={armKeyboard}
		>Try keyboard replacement</button
	>
	{#if pasteMode}
		<button
			id="project-paste-sample"
			disabled={!ready || point !== 0 || armed}
			onclick={pasteSample}>Paste sample rich text</button
		>
	{/if}
	<button id="project-undo" disabled={!ready} onclick={() => navigateHistory(() => session?.undo())}
		>Undo project action</button
	>
	<button id="project-redo" disabled={!ready} onclick={() => navigateHistory(() => session?.redo())}
		>Redo project action</button
	>
</section>
<section class="controls" aria-label="Project history points">
	{#each { length: pointCount } as _, id (id)}
		<button
			id={`project-history-${id}`}
			aria-current={id === point ? 'true' : undefined}
			onclick={() => navigateHistory(() => session?.selectHistoryPoint(id))}
			>{id === 0 ? 'Starting point' : `History point ${id}`}{id === point
				? ' (active)'
				: ''}</button
		>
		<button
			id={`project-preview-${id}`}
			aria-pressed={preview?.id === id}
			onclick={() => previewChapter(id)}
			>Preview Chapter Five at {id === 0 ? 'the starting point' : `point ${id}`}</button
		>
	{/each}
</section>
{#if preview}
	<section aria-label="Compare Chapter Five">
		<h2>Compare Chapter Five</h2>
		<div class="comparison">
			<section id="project-preview-current">
				<h3>Current draft</h3>
				<p>{currentChapterText}</p>
				<p>Linked note: {hasNote ? currentNote : 'None'}</p>
			</section>
			<section id="project-preview-source">
				<h3>History point {preview.id}</h3>
				<p>{previewText(preview.chapter.doc)}</p>
				<p>Linked note: {preview.chapter.notes[0]?.text ?? 'None'}</p>
			</section>
		</div>
		<button id="project-apply-preview" disabled={hasDraft || armed} onclick={applyPreview}
			>Use this Chapter Five</button
		>
		<button onclick={() => (preview = undefined)}>Close comparison</button>
	</section>
{/if}
<section class="controls" aria-label="Project save">
	<button id="project-save" disabled={!ready} onclick={save}>Save project</button>
	{#if !autosave && !pasteMode}
		<button
			id="project-save-close"
			disabled={!ready || closeTarget !== undefined}
			onclick={requestClose}>{needsRetry ? 'Retry Save and close' : 'Save and close'}</button
		>
	{/if}
	<label
		><input id="project-pause" type="checkbox" bind:checked={pauseNext} /> Pause next native write</label
	>
	<label
		><input id="project-fail" type="checkbox" bind:checked={failNext} /> Fail next native write</label
	>
	<button id="project-check-pause" disabled={!busy} onclick={checkPause}>Check native status</button
	>
	<button id="project-release" disabled={!busy} onclick={resume}>Resume native write</button>
	<button id="project-reopen" disabled={!ready} onclick={reopen}
		>Reopen stored revision for inspection</button
	>
	<button id="project-restart" disabled={!ready || !clean || armed || hasDraft} onclick={restart}
		>Close and reopen saved editor</button
	>
</section>
<p role="status" id="project-save-status">{saveStatus}</p>
{#if !autosave && !pasteMode}
	<p role="status" id="project-close-status">{closeStatus}</p>
{/if}
<p role="status" id="project-native-status">{nativeStatus}</p>
<section aria-label="Project note">
	<label for="project-note">Research note</label>
	<textarea
		id="project-note"
		disabled={!hasNote}
		value={noteText}
		oninput={(event) => updateDraft('note', event.currentTarget.value)}></textarea>
	<button
		id="project-edit-note"
		disabled={!hasNote}
		onclick={() => perform(() => session?.editNote(noteText))}>Apply note edit</button
	>
</section>
<section aria-label="Chapter Six">
	<label for="project-second-chapter">Chapter Six</label>
	<textarea
		id="project-second-chapter"
		disabled={!ready}
		value={secondText}
		oninput={(event) => updateDraft('chapter', event.currentTarget.value)}></textarea>
	<button
		id="project-edit-second"
		disabled={!ready}
		onclick={() => perform(() => session?.editSecondChapter(secondText))}
		>Apply Chapter Six edit</button
	>
</section>
<section aria-labelledby="project-share-heading">
	<h2 id="project-share-heading">Offline share copy</h2>
	<p>
		Export Chapter Five and its linked note from the saved active point. Make and save a project
		edit first to create a saved history point.
	</p>
	<button disabled={!canExport || hasDraft || armed} onclick={exportShare}
		>Export Chapter Five share copy</button
	>
	<p>Choose the returned file and review it before applying any changes to the project.</p>
	<label
		>Choose returned share file <input
			type="file"
			accept=".json,application/json"
			disabled={!ready || readingShare}
			onchange={loadReturnedShare}
		/></label
	>
	{#if shareFile}
		<p>Selected file: {shareFile.name}</p>
	{/if}
	<button disabled={!shareFile} onclick={reviewShare}>Review returned copy</button>
	<p id="project-share-status" role="status">{shareMessage}</p>
	{#if shareReview}
		<div class="comparison share-comparison">
			{#each shareVersions as { key, label } (key)}
				<section aria-label={label}>
					<h3>{label}</h3>
					<p>{previewText(shareReview[key].doc)}</p>
					<p>Linked note: {shareReview[key].notes[0]?.text ?? 'None'}</p>
				</section>
			{/each}
		</div>
	{/if}
	<button disabled={shareReview?.status !== 'ready' || hasDraft || armed} onclick={applyShare}
		>Apply returned Chapter Five</button
	>
	{#if shareReview?.status === 'ready' && (hasDraft || armed)}
		<p>Finish the pending project edit before applying the returned copy.</p>
	{/if}
</section>
<OfflineShareFixture />
<details>
	<summary>Inspect live session and reopened revision</summary>
	<output id="project-summary">{summary}</output>
	<output id="project-reopened">{reopened}</output>
</details>
<section aria-label="Chapter Five projection" bind:this={host}></section>

<style>
	.comparison {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 1rem;
	}
	.share-comparison {
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr));
	}
	.comparison p {
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	section :global(.ProseMirror) {
		font: 16px / 20px monospace;
		white-space: pre-wrap;
	}
	section :global(.prosemirror-page) {
		box-sizing: border-box;
		width: 360px;
		height: 256px;
		padding: 12px;
		border: 1px solid;
		margin-bottom: 12px;
	}
	section :global(.prosemirror-page > p) {
		margin: 0;
	}
	output {
		display: block;
		overflow-wrap: anywhere;
	}
</style>
