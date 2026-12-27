<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { invoke } from '@tauri-apps/api/core';
	import 'prosemirror-view/style/prosemirror.css';
	import { undo, redo, undoDepth } from 'prosemirror-history';
	import type { Node } from 'prosemirror-model';
	import { TextSelection } from 'prosemirror-state';
	import type { EditorView } from 'prosemirror-view';
	import { decodeChapter, createPreviewState } from '$lib/editor/local-project/document';
	import Paginator from '$lib/components/pagination/Paginator.svelte';
	import { PageQueue } from '$lib/components/pagination/queue.svelte';
	import { PageObserver } from '$lib/editor/state/page-observer.svelte';
	import { PageLayoutManager } from '$lib/editor/state/page-layout.svelte';
	import Editors from '$lib/editor/prosemirror/prose-mirror-editor.svelte';
	import { createView } from '$lib/editor/prosemirror/view/editor';
	import { PAGINATION_TRANSACTION_META_KEY } from '$lib/editor/prosemirror/view/constants';
	import editorEvents, {
		ProseMirrorEventBusEventType,
		type ProseMirrorEventBusEvent,
	} from '$lib/editor/state/event-bus.svelte';
	import { decodeAuthoredContent, encodeAuthoredContent } from './authored-content-probe';
	import { encodeMarkedContent, markerSchema } from './layout-marker-model';
	import {
		prepareJoinedHeadingEdit,
		prepareSingleHeadingHistory,
	} from './layout-marker-transactions';
	import { createMarkedPageProvenance } from './marked-page-provenance';

	const {
		marked = false,
		repair = false,
		gitTrial = false,
		checkTrial = false,
		restartPhase,
	}: {
		marked?: boolean;
		repair?: boolean;
		gitTrial?: boolean;
		checkTrial?: boolean;
		restartPhase?: 'write' | 'read';
	} = $props();
	const provenance = createMarkedPageProvenance();
	const markedLayout = new PageLayoutManager(provenance.hooks);

	const id = 'paginated-project-chapter-probe';
	const longText = 'The lantern swung above the empty road. '.repeat(11).trimEnd();
	const paragraph = (value: string, mark?: string) => ({
		type: 'paragraph',
		content: [{ type: 'text', text: value, ...(mark && { marks: [{ type: mark }] }) }],
	});
	const heading = (value: string) => ({
		type: 'heading',
		attrs: { level: 2 },
		content: [{ type: 'text', text: value }],
	});
	const encodeBody = (content: readonly object[]) => JSON.stringify({ type: 'doc', content });
	const bodies = {
		first: encodeBody([
			heading('First chapter'),
			{ type: 'paragraph' },
			paragraph('The door was open.', 'bold'),
			{ type: 'pageEnd' },
			paragraph(longText, 'italic'),
		]),
		second: encodeBody([heading('Second chapter'), paragraph('A different chapter.')]),
		heading: encodeBody([heading(longText)]),
		many: encodeBody(
			Array.from({ length: 12 }, (_, index) =>
				paragraph(`Paragraph ${index + 1}. ${longText}`, 'italic'),
			),
		),
	};
	type ChapterId = keyof typeof bodies;
	const captures = new Map<ChapterId, string>();
	let current: ChapterId = 'first';
	let width = $state(500);
	let mount: HTMLDivElement;
	let viewport: HTMLDivElement;
	let disposeView: (() => void) | undefined;
	let report = $state('');
	let source = $state('');
	let captured = $state('');
	let refusal = $state('');
	let layoutFault = $state('');
	let editedMarkedHeading = false;
	type TrialChapter = 0 | 1;
	type TrialDocuments = [string, string];
	type GitTrialState = {
		active: string;
		saved: string;
		parent: string | null;
		snapshot: { title: string; documents: TrialDocuments };
		processId: number;
		revisions: { id: string; parent: string | null; title: string }[];
	};
	type GitAction = 'status' | 'record' | 'undo' | 'visit' | 'save' | 'reopen';
	let trial = $state<GitTrialState>();
	let trialTitle = $state('');
	let trialBusy = $state(false);
	let trialError = $state('');
	let trialLayoutDoc: Node | undefined;
	let trialChapter = $state<TrialChapter>(0);
	let trialDrafts: TrialDocuments | undefined;

	type ParagraphCounts = { nonempty: number; blank: number };
	type ReflowChange = { type: string; before: ParagraphCounts; after: ParagraphCounts };
	let reflowChanges: ReflowChange[] | undefined;

	function paragraphCounts(doc: Node): ParagraphCounts | undefined {
		try {
			const blocks: { type: string; content?: unknown[] }[] = JSON.parse(
				encodeAuthoredContent(doc),
			);
			const counts = { nonempty: 0, blank: 0 };
			for (const block of blocks) {
				if (block.type === 'paragraph') {
					if (block.content?.length) {
						counts.nonempty++;
					} else {
						counts.blank++;
					}
				}
			}
			return counts;
		} catch {
			return undefined;
		}
	}

	function recordReflow(change: { id: string; event: ProseMirrorEventBusEvent }): void {
		if (
			!reflowChanges ||
			change.id !== id ||
			change.event.type !== ProseMirrorEventBusEventType.PreUpdate
		) {
			return;
		}
		const { tr } = change.event;
		const meta = tr.getMeta(PAGINATION_TRANSACTION_META_KEY);
		if (!tr.docChanged || typeof meta?.type !== 'string') {
			return;
		}
		const before = paragraphCounts(tr.before);
		const after = paragraphCounts(tr.doc);
		if (before && after && (before.blank !== after.blank || before.nonempty !== after.nonempty)) {
			reflowChanges.push({ type: meta.type, before, after });
		}
	}

	function reflowMarkedChapter(): void {
		const view = Editors.get(id)?.view;
		if (!marked || !view || layoutFault) {
			return;
		}
		try {
			let steps = 0;
			for (const _ of markedLayout.paginateRange(id, view, 0)) {
				steps++;
				if (steps >= 40) {
					throw new Error('Marked paginator exceeded the fixture step limit');
				}
			}
		} catch (error) {
			layoutFault = error instanceof Error ? error.message : String(error);
		}
	}

	function replaceJoinedHeading(view: EditorView, event: InputEvent): boolean {
		const text = event.data;
		if (
			!event.cancelable ||
			event.inputType !== 'insertText' ||
			!text ||
			event.isComposing ||
			view.composing
		) {
			return false;
		}
		const state = view.state;
		const layout = prepareJoinedHeadingEdit(state, text);
		if (!layout) {
			return false;
		}
		event.preventDefault();
		view.dispatch(layout);
		if (view.state !== state) {
			view.dispatch(view.state.tr.insertText(text).scrollIntoView());
			editedMarkedHeading = true;
		}
		return true;
	}

	function trialBeforeInput(view: EditorView, event: InputEvent): boolean {
		if (replaceJoinedHeading(view, event)) {
			return true;
		}
		const { $from: from, $to: to } = view.state.selection;
		if (
			event.inputType === 'insertText' &&
			!event.isComposing &&
			from.sameParent(to) &&
			from.parent.isTextblock
		) {
			return false;
		}
		event.preventDefault();
		return true;
	}

	function trialHistoryKey(_view: EditorView, event: KeyboardEvent): boolean {
		const shortcut = event.metaKey || event.ctrlKey;
		const key = event.key.toLowerCase();
		if (!shortcut || (key !== 'z' && key !== 'y')) {
			return false;
		}
		if (key === 'z' && !event.shiftKey && trial?.parent) {
			void runTrial('undo');
		}
		return true;
	}

	function captureTrialChapter(view: EditorView): void {
		if (view.composing || !trialDrafts) {
			throw new Error('Finish editing before changing revisions or chapters.');
		}
		if (view.state.doc !== trialLayoutDoc) {
			reflowMarkedChapter();
			trialLayoutDoc = view.state.doc;
		}
		const body = encodeCandidate(view.state.doc);
		trialDrafts[trialChapter] = JSON.stringify(body.toJSON());
	}

	function selectTrialChapter(chapter: TrialChapter): void {
		const view = Editors.get(id)?.view;
		if (chapter === trialChapter || !trialDrafts || !view || trialBusy) {
			return;
		}
		trialError = '';
		try {
			captureTrialChapter(view);
			trialChapter = chapter;
			open('heading', trialDrafts[chapter]);
		} catch (error) {
			trialError = error instanceof Error ? error.message : String(error);
		}
	}

	async function runTrial(kind: GitAction, target?: string): Promise<void> {
		if (trialBusy || (kind !== 'status' && !trial)) {
			return;
		}
		trialError = '';
		let lockedView: EditorView | undefined;
		try {
			const base = trial?.active;
			let request: object = { kind, base, ...(target ? { target } : {}) };
			if (trial) {
				const view = Editors.get(id)?.view;
				if (!view || !trialDrafts) {
					throw new Error('Expected an open chapter and project draft.');
				}
				captureTrialChapter(view);
				const unchanged =
					trialTitle === trial.snapshot.title &&
					trialDrafts.every((body, chapter) =>
						decodeChapter(body).eq(decodeChapter(trial!.snapshot.documents[chapter])),
					);
				if (kind === 'record') {
					if (unchanged) {
						return;
					}
					request = { kind, base, title: trialTitle, documents: [...trialDrafts] };
				} else if (!unchanged) {
					throw new Error('Record the current edits before saving or changing revisions.');
				}
				lockedView = view;
			}
			trialBusy = true;
			lockedView?.setProps({ editable: () => false });
			const next = await invoke<GitTrialState>('manuscript_history_trial', { request });
			trial = next;
			trialTitle = next.snapshot.title;
			trialDrafts = [...next.snapshot.documents];
			if (kind !== 'record' && kind !== 'save') {
				open('heading', trialDrafts[trialChapter]);
			}
		} catch (error) {
			trialError = error instanceof Error ? error.message : String(error);
		} finally {
			if (lockedView && !lockedView.isDestroyed) {
				lockedView.setProps({ editable: () => true });
			}
			trialBusy = false;
		}
	}

	function open(chapter: ChapterId, restored?: string): void {
		disposeView?.();
		current = chapter;
		editedMarkedHeading = false;
		reflowChanges = undefined;
		source = restored ?? captures.get(chapter) ?? bodies[chapter];
		const draft = decodeChapter(source);
		const { doc } = createPreviewState(draft);
		const initial = marked ? markerSchema.nodeFromJSON(doc.toJSON()) : doc;
		disposeView = createView(id, chapter, initial, mount, viewport);
		if (gitTrial) {
			Editors.get(id)?.view.setProps({
				handleDOMEvents: { beforeinput: trialBeforeInput },
				handleKeyDown: trialHistoryKey,
				handlePaste: () => true,
				handleDrop: () => true,
			});
		} else if (marked && repair && chapter === 'heading') {
			Editors.get(id)?.view.setProps({ handleDOMEvents: { beforeinput: replaceJoinedHeading } });
		}
		viewport.scrollTop = 0;
		report = '';
		refusal = '';
		layoutFault = '';
		reflowMarkedChapter();
		if (gitTrial) {
			trialLayoutDoc = Editors.get(id)?.view.state.doc;
		}
	}

	async function changePageWidth(): Promise<void> {
		width = width === 500 ? 250 : 500;
		await tick();
		if (marked) {
			reflowMarkedChapter();
		} else {
			reflowChanges ??= [];
			PageObserver.invalidateAll();
		}
	}

	function inspect(): void {
		const entry = Editors.get(id);
		if (!entry) {
			return;
		}
		const observer = PageObserver.map[entry.viewId];
		const { state } = entry.view;
		const { doc } = state;
		const settled =
			!!observer &&
			observer.paginatedTo >= PageObserver.target(observer) &&
			!PageQueue.jobs.some((job) => job.viewId === entry.viewId);
		report = JSON.stringify({
			settled: marked ? !layoutFault : settled,
			pages: doc.childCount,
			viewedPage: observer?.viewedPage,
			paginatedTo: marked ? doc.childCount : observer?.paginatedTo,
			markers: marked ? provenance.counts : undefined,
			undoDepth: undoDepth(state),
			pageWidth: width,
			document: doc.toJSON(),
			reflowChanges,
		});
	}

	function encodeCandidate(doc: Node): Node {
		if (layoutFault) {
			throw new Error(layoutFault);
		}
		const projected = marked ? encodeMarkedContent(doc) : encodeAuthoredContent(doc);
		const blocks: unknown = JSON.parse(projected);
		const body = decodeChapter(JSON.stringify({ type: 'doc', content: blocks }));
		const normalized = createPreviewState(body).doc;
		if (!normalized.eq(decodeAuthoredContent(projected))) {
			throw new Error('The current project format cannot represent all of this formatting.');
		}
		return body;
	}

	function snapshot(): void {
		const entry = Editors.get(id);
		if (!entry) {
			return;
		}
		captured = '';
		refusal = '';
		try {
			const body = encodeCandidate(entry.view.state.doc);
			// This is a candidate from the fixture encoder, not a safe production Save path.
			captured = JSON.stringify(body.toJSON());
			captures.set(current, captured);
		} catch (error) {
			refusal = error instanceof Error ? error.message : String(error);
		}
	}

	function history(command: typeof undo): void {
		const view = Editors.get(id)?.view;
		if (!view) {
			return;
		}
		if (editedMarkedHeading && command(view.state)) {
			try {
				const layout = prepareSingleHeadingHistory(view.state);
				if (layout.docChanged) {
					view.dispatch(layout);
				}
			} catch (error) {
				layoutFault = error instanceof Error ? error.message : String(error);
				return;
			}
		}
		command(view.state, (tr) => view.dispatch(tr));
		reflowMarkedChapter();
	}

	function selectAcrossMarkedBoundary(): void {
		const view = Editors.get(id)?.view;
		if (!view || !marked) {
			return;
		}
		let token: string | undefined;
		let from: number | undefined;
		let to: number | undefined;
		view.state.doc.descendants((node, position) => {
			if (!token && node.attrs.layoutOut) {
				token = node.attrs.layoutOut;
				from = position + node.nodeSize - 2;
			} else if (token && node.attrs.layoutIn === token) {
				to = position + 2;
			}
			return !node.isTextblock;
		});
		if (from !== undefined && to !== undefined) {
			const selection = TextSelection.create(view.state.doc, from, to);
			view.dispatch(view.state.tr.setSelection(selection).scrollIntoView());
			view.focus();
		}
	}

	function requireTrial(): GitTrialState {
		if (!trial || trialError || layoutFault) {
			throw new Error(trialError || layoutFault || 'Git trial did not return a snapshot.');
		}
		return trial;
	}

	function replaceTrialSelection(chapter: TrialChapter, text: string): void {
		selectTrialChapter(chapter);
		requireTrial();
		const view = Editors.get(id)?.view;
		selectAcrossMarkedBoundary();
		if (!view || view.state.selection.empty) {
			throw new Error('Expected a selection across a marked heading boundary.');
		}
		view.dom.dispatchEvent(
			new InputEvent('beforeinput', {
				inputType: 'insertText',
				data: text,
				bubbles: true,
				cancelable: true,
			}),
		);
	}

	function verifyMountedChapters(expected: [string, string]): void {
		const snapshot = requireTrial().snapshot;
		for (const chapter of [0, 1] as const) {
			selectTrialChapter(chapter);
			requireTrial();
			const view = Editors.get(id)?.view;
			if (!view) {
				throw new Error('The restored chapter was not mounted.');
			}
			const body = encodeCandidate(view.state.doc);
			const heading = body.firstChild?.textContent ?? '';
			const edits = heading.match(/[XYZ]/g)?.join('') ?? '';
			if (
				edits !== expected[chapter] ||
				body.child(1).type.name !== 'pageEnd' ||
				!body.eq(decodeChapter(snapshot.documents[chapter]))
			) {
				throw new Error(
					`Chapter ${chapter + 1} did not restore the expected edit and explicit break.`,
				);
			}
		}
	}

	async function prepareBranches(): Promise<void> {
		const a = requireTrial();
		replaceTrialSelection(0, 'X');
		replaceTrialSelection(1, 'Y');
		trialTitle = 'Outline B';
		await runTrial('record');
		const b = requireTrial();
		if (b.parent !== a.active) {
			throw new Error('B must be one revision of both changes.');
		}
		verifyMountedChapters(['X', 'Y']);
		await runTrial('undo');
		if (requireTrial().active !== a.active || trialTitle !== a.snapshot.title) {
			throw new Error('Undo did not restore the original outline and chapters together.');
		}
		verifyMountedChapters(['', '']);
		replaceTrialSelection(1, 'Z');
		trialTitle = 'Outline C';
		await runTrial('record');
		const c = requireTrial();
		if (c.parent !== a.active || c.active === b.active) {
			throw new Error('C must be a separate child of A.');
		}
		await runTrial('visit', b.active);
		await runTrial('save');
		await runTrial('visit', c.active);
		const state = requireTrial();
		if (state.saved !== b.active || state.active !== c.active) {
			throw new Error('Visiting C moved the saved pointer away from B.');
		}
	}

	async function verifyReopen(): Promise<void> {
		const state = requireTrial();
		const a = state.revisions.find(({ title }) => title === 'First chapter');
		const b = state.revisions.find(({ title }) => title === 'Outline B');
		const c = state.revisions.find(({ title }) => title === 'Outline C');
		if (
			!a ||
			!b ||
			!c ||
			a.parent !== null ||
			b.parent !== a.id ||
			c.parent !== a.id ||
			state.active !== b.id ||
			state.saved !== b.id ||
			state.revisions.length !== 3
		) {
			throw new Error('Open did not restore saved B with both retained paths to A.');
		}
		verifyMountedChapters(['X', 'Y']);
		await runTrial('visit', a.id);
		verifyMountedChapters(['', '']);
		await runTrial('visit', c.id);
		verifyMountedChapters(['', 'Z']);
		await runTrial('visit', b.id);
		verifyMountedChapters(['X', 'Y']);
		if (requireTrial().saved !== b.id) {
			throw new Error('Visiting retained revisions changed the saved pointer.');
		}
	}

	async function checkPackagedTrial(): Promise<void> {
		const strategy = restartPhase
			? `git-history-restart-${restartPhase}`
			: 'git-history-trial-check';
		try {
			if (restartPhase !== 'read') {
				await prepareBranches();
			}
			if (!restartPhase) {
				await runTrial('reopen');
			}
			if (restartPhase !== 'write') {
				await verifyReopen();
			}
			const { active, saved, processId, revisions } = requireTrial();
			await invoke('manuscript_benchmark_finish', {
				report: {
					strategy,
					active,
					saved,
					processId,
					retainedRevisions: revisions.map(({ id }) => id),
				},
			});
		} catch (error) {
			const detail = error instanceof Error ? error.message : String(error);
			await invoke('manuscript_benchmark_finish', { report: { strategy, error: detail } });
		}
	}

	async function startTrial(): Promise<void> {
		await tick();
		await document.fonts.ready;
		await runTrial('status');
		if (checkTrial) {
			await checkPackagedTrial();
		}
	}

	function centerParagraph(): void {
		const view = Editors.get(id)?.view;
		if (!view) {
			return;
		}
		const paragraph = view.state.doc.firstChild?.lastChild;
		if (paragraph?.type.name === 'paragraph') {
			const position = view.state.doc.firstChild!.nodeSize - paragraph.nodeSize - 1;
			view.dispatch(
				view.state.tr.setNodeMarkup(position, undefined, { ...paragraph.attrs, align: 'center' }),
			);
		}
	}

	onMount(() => {
		if (gitTrial) {
			width = 250;
			void startTrial();
		} else {
			open('first');
		}
		const stop = editorEvents.subscribe(recordReflow);
		return () => {
			stop();
			disposeView?.();
		};
	});
</script>

{#if gitTrial}
	<h1>Git project history trial</h1>
	<p>
		Record one snapshot for changes to either chapter or the outline title. Save marks the current
		revision without removing alternates. This is a disposable generated project.
	</p>
	<label>Outline title <input bind:value={trialTitle} disabled={!trial || trialBusy} /></label>
	<button disabled={!trial || trialBusy || trialChapter === 0} onclick={() => selectTrialChapter(0)}
		>Chapter 1</button
	>
	<button disabled={!trial || trialBusy || trialChapter === 1} onclick={() => selectTrialChapter(1)}
		>Chapter 2</button
	>
	<button disabled={!trial || trialBusy} onclick={selectAcrossMarkedBoundary}
		>Select across marked boundary</button
	>
	<button disabled={!trial || trialBusy} onclick={() => runTrial('record')}>Record revision</button>
	<button disabled={!trial?.parent || trialBusy} onclick={() => runTrial('undo')}
		>Undo revision</button
	>
	<button disabled={!trial || trialBusy} onclick={() => runTrial('save')}>Save revision</button>
	<button disabled={!trial || trialBusy} onclick={() => runTrial('reopen')}
		>Reopen saved revision</button
	>
	{#if trial}
		<p data-testid="git-trial-current">
			Current: {trial.active.slice(0, 8)} · Saved: {trial.saved.slice(0, 8)}
		</p>
		<ul aria-label="Retained revisions">
			{#each trial.revisions as revision (revision.id)}
				<li>
					<button
						disabled={trialBusy || revision.id === trial.active}
						onclick={() => runTrial('visit', revision.id)}
					>
						{revision.title} ({revision.id.slice(0, 8)}){revision.id === trial.saved
							? ' — saved'
							: ''}
					</button>
				</li>
			{/each}
		</ul>
	{/if}
	{#if trialError || layoutFault}<p role="alert">{trialError || layoutFault}</p>{/if}
{:else}
	{#if marked}
		<button onclick={reflowMarkedChapter}>Reflow marked pages</button>
		<button onclick={selectAcrossMarkedBoundary}>Select across marked boundary</button>
	{:else}
		<Paginator />
	{/if}
	<button onclick={() => open('first')}>Open first chapter</button>
	<button onclick={() => open('second')}>Open second chapter</button>
	<button onclick={() => open('heading')}>Open long heading chapter</button>
	<button onclick={() => open('many')}>Open long project chapter</button>
	<button onclick={changePageWidth}>Change document page width</button>
	<button onclick={() => history(undo)}>Undo chapter edit</button>
	<button onclick={() => history(redo)}>Redo chapter edit</button>
	<button onclick={centerParagraph}>Center paragraph</button>
	<button onclick={inspect}>Inspect chapter pagination</button>
	<button onclick={snapshot}>Capture candidate</button>
	<output data-testid="project-page-source" hidden>{source}</output>
	<output data-testid="project-page-state" hidden>{report}</output>
	<output data-testid="project-page-capture" hidden>{captured}</output>
	{#if refusal || layoutFault}<p role="alert">{refusal || layoutFault}</p>{/if}
{/if}
<div
	class="viewport"
	data-testid="project-page-viewport"
	style:--fixture-width={`${width}px`}
	bind:this={viewport}
>
	<div bind:this={mount}></div>
</div>

<style>
	.viewport {
		height: 880px;
		overflow: auto;
	}
	.viewport :global(.ProseMirror) {
		font: 16px / 20px monospace;
	}
	.viewport :global(.prosemirror-page) {
		box-sizing: border-box;
		width: var(--fixture-width);
		height: 230px;
		padding: 12px;
		margin-block-end: 12px;
		border: 1px solid;
	}
	.viewport :global(.prosemirror-page > p),
	.viewport :global(.prosemirror-page > h2) {
		margin: 0;
	}
</style>
