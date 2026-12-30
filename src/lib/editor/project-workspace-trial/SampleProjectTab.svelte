<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { Selection } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import type { TabComponentProps } from '../state/tabs/tab-state-registry.svelte';
	import type { DesktopProjectSnapshot, ManualProjectTabData } from './desktop-project';
	import { createChapterDraft, createSampleChapterSix, createSampleDraft } from './draft';
	import {
		isDesktopManualTrial,
		isDesktopReopenTrial,
		isDesktopResumeTrial,
		isDesktopSaveTrial,
		isGitCatalogEditTrial,
		isGitEditTrial,
		isGitInspectTrial,
	} from './desktop-mode';
	import type { GitInspectionTabData } from './git-inspection';
	import SamplePagePreview from './SamplePagePreview.svelte';
	import SampleSaveTrial from './SampleSaveTrial.svelte';
	import type { DraftSnapshot } from './simulated-writer';
	import {
		movedOrder,
		originalOrder,
		sampleChapterSix,
		sampleProject,
		type ChapterOrder,
	} from './sample';

	const { id, tabs, data }: TabComponentProps = $props();
	const desktop = isDesktopSaveTrial();
	const reopen = isDesktopReopenTrial();
	const resume = isDesktopResumeTrial();
	const manual = isDesktopManualTrial();
	const gitInspect = isGitInspectTrial();
	const gitEdit = isGitEditTrial() || isGitCatalogEditTrial();
	const gitSample = gitInspect || gitEdit;
	const gitReport = $derived(
		gitSample ? (data as GitInspectionTabData | undefined)?.gitInspection : undefined,
	);
	const gitReadOnly = $derived(gitInspect || gitReport?.recovery !== undefined);
	const startsNewDesktopProject = desktop && !reopen && !resume && !manual && !gitSample;
	let draft = $state.raw(reopen || resume || manual || gitSample ? null : createSampleDraft());
	let order = $state.raw<ChapterOrder | undefined>(
		startsNewDesktopProject ? originalOrder : undefined,
	);
	const displayedOrder = $derived(order ?? gitReport?.order);
	let chapterSix = startsNewDesktopProject ? createSampleChapterSix() : undefined;
	let revision = $state(0);
	let savedBaseline = $state<number>();
	let editorHost = $state<HTMLDivElement>();
	let editorReady = $state(false);
	let loadError = $state('');
	let loadAlert = $state<HTMLParagraphElement>();
	let desktopEditor: EditorView | undefined;

	function prepend(text: string): void {
		const view = desktopEditor;
		if (!view) {
			throw new Error('The desktop sample editor is not mounted.');
		}
		view.focus();
		const selection = Selection.atStart(view.state.doc);
		view.dispatch(view.state.tr.setSelection(selection));
		view.pasteText(text);
	}

	function capture(): DraftSnapshot {
		if (!draft) {
			throw new Error('No editable sample draft is open.');
		}
		return { revision, doc: draft.doc };
	}

	function captureProject(): DesktopProjectSnapshot {
		if (!order || !chapterSix) {
			throw new Error('No editable desktop sample project is open.');
		}
		return { ...capture(), order, chapterSix };
	}

	function moveChapterSix(): void {
		if (!order || !draft) {
			return;
		}
		order = order[0] === 'chapter-six' ? originalOrder : movedOrder;
		revision++;
	}

	function restoreOutline(savedOrder: ChapterOrder): void {
		order = savedOrder;
	}

	function activate(): void {
		tabs.activate(id);
	}

	function mountDraft() {
		if (!draft || !editorHost) {
			return;
		}
		const view = new EditorView(editorHost, {
			state: draft,
			attributes: {
				role: 'textbox',
				'aria-multiline': 'true',
				'aria-label': 'Edit Chapter Five',
			},
			handleDOMEvents: {
				focus() {
					activate();
					return false;
				},
			},
			dispatchTransaction(this: EditorView, transaction) {
				const next = this.state.apply(transaction);
				if (next.doc !== this.state.doc) {
					revision++;
				}
				draft = next;
				this.updateState(draft);
			},
		});
		if (desktop) {
			desktopEditor = view;
		}
		editorReady = true;
		return () => {
			desktopEditor = undefined;
			view.destroy();
		};
	}

	onMount(() => {
		if (gitReadOnly) {
			return;
		}
		if (!resume && !manual && !gitEdit) {
			return mountDraft();
		}

		let dispose: (() => void) | undefined;
		const lifetime = new AbortController();
		async function installSnapshot(snapshot: DesktopProjectSnapshot): Promise<void> {
			lifetime.signal.throwIfAborted();
			const opened = createChapterDraft(snapshot.doc);
			revision = snapshot.revision;
			savedBaseline = snapshot.revision;
			order = snapshot.order;
			chapterSix = snapshot.chapterSix;
			draft = opened;
			await tick();
			lifetime.signal.throwIfAborted();
			dispose = mountDraft();
		}

		async function loadDraft(): Promise<void> {
			if (gitEdit) {
				const report = gitReport;
				if (!report) {
					throw new Error('The selected Git sample did not reach its workspace tab.');
				}
				const { doc, order, chapterSix } = report;
				await installSnapshot({ revision: 0, doc, order, chapterSix });
				return;
			}
			if (manual) {
				const tabData = data as ManualProjectTabData | undefined;
				if (!tabData?.manualSnapshot) {
					throw new Error('The selected sample project did not reach its workspace tab.');
				}
				await installSnapshot(tabData.manualSnapshot);
				return;
			}
			const { loadDesktopProject, reportBusyRefusal, writerBusyMessage } =
				await import('./desktop-project');
			lifetime.signal.throwIfAborted();
			let snapshot: DesktopProjectSnapshot;
			try {
				snapshot = await loadDesktopProject(2);
			} catch (error) {
				lifetime.signal.throwIfAborted();
				if (error !== writerBusyMessage) {
					throw error;
				}
				loadError = writerBusyMessage;
				await tick();
				lifetime.signal.throwIfAborted();
				const sample = loadAlert?.closest('[aria-label="Sample project"]');
				if (
					!sample ||
					loadAlert?.textContent !== writerBusyMessage ||
					sample.querySelector('.ProseMirror, [data-chapter-id]')
				) {
					throw new Error('The workspace did not refuse editing without a fallback.');
				}
				await reportBusyRefusal();
				return;
			}
			await installSnapshot(snapshot);
		}
		void loadDraft().catch((error: unknown) => {
			if (!lifetime.signal.aborted) {
				loadError ||= 'Could not reopen the saved sample project for editing.';
				console.error('Desktop trial could not resume the chapter', error);
			}
		});
		return () => {
			lifetime.abort();
			dispose?.();
		};
	});
</script>

<section class="sample" aria-label="Sample project">
	<h2>Sample project</h2>
	<nav aria-label="Project outline">
		<ul>
			<li>
				<span>{sampleProject.series}</span>
				<ul>
					<li>
						<span>{sampleProject.book}</span>
						{#if displayedOrder}
							<ol aria-label="Chapter order">
								{#each displayedOrder as chapterId (chapterId)}
									<li
										data-chapter-id={chapterId}
										aria-current={chapterId === 'chapter-five' ? 'true' : undefined}
									>
										{chapterId === 'chapter-five' ? sampleProject.chapter : sampleChapterSix.title}
									</li>
								{/each}
							</ol>
							{#if draft && !gitReadOnly}
								<button type="button" data-move-chapter-six onclick={moveChapterSix}>
									{displayedOrder[0] === 'chapter-six'
										? 'Move Chapter Six after Chapter Five'
										: 'Move Chapter Six before Chapter Five'}
								</button>
							{/if}
						{:else if !desktop}
							<ul>
								<li aria-current="true">{sampleProject.chapter}</li>
							</ul>
						{/if}
					</li>
				</ul>
			</li>
		</ul>
	</nav>
	{#if gitReadOnly}
		{#if gitReport}
			{#await import('./GitInspectionPane.svelte') then { default: GitInspectionPane }}
				<GitInspectionPane {id} active={tabs.active === id} {activate} report={gitReport} />
			{:catch}
				<p role="alert">Could not display the saved Git revision.</p>
			{/await}
		{:else}
			<p role="alert">The saved Git revision did not reach the workspace.</p>
		{/if}
	{:else if reopen}
		{#await import('./DesktopReopenTrial.svelte') then { default: DesktopReopenTrial }}
			<DesktopReopenTrial {id} active={tabs.active === id} {activate} {restoreOutline} />
		{/await}
	{:else if draft}
		<section aria-label="Authored chapter">
			<h3>Authored chapter</h3>
			<div class="draft" bind:this={editorHost}></div>
		</section>
		{#if manual && editorReady && savedBaseline !== undefined}
			{#await import('./ManualProjectSave.svelte') then { default: ManualProjectSave }}
				<ManualProjectSave {revision} capture={captureProject} {savedBaseline} />
			{:catch}
				<p role="alert">Could not load the sample project save controls.</p>
			{/await}
		{:else if gitEdit && gitReport && editorReady}
			{#await import('./GitSampleSave.svelte') then { default: GitSampleSave }}
				<GitSampleSave openedCommit={gitReport.commit} {revision} capture={captureProject} />
			{:catch}
				<p role="alert">Could not load the Git sample save controls.</p>
			{/await}
		{:else if desktop && !manual && !gitEdit && editorReady}
			{#await import('./DesktopSaveTrial.svelte') then { default: DesktopSaveTrial }}
				<DesktopSaveTrial {revision} capture={captureProject} {prepend} {savedBaseline} />
			{/await}
		{:else if !desktop}
			<SampleSaveTrial {revision} {capture} />
		{/if}
		{#if tabs.active === id}
			{#key draft.doc}
				<SamplePagePreview {id} doc={draft.doc} />
			{/key}
		{/if}
	{:else if loadError}
		<p role="alert" bind:this={loadAlert}>{loadError}</p>
	{:else}
		<p role="status">Opening the saved sample chapter for editing…</p>
	{/if}
</section>

<style>
	.sample {
		box-sizing: border-box;
		height: 100%;
		overflow: auto;
		padding: 1rem;
		border-inline-start: 1px solid hsl(var(--border));
	}

	.sample > :not(:first-child) {
		margin-block-start: 1rem;
	}

	ul {
		list-style: disc;
		padding-inline-start: 1.5rem;
	}

	ol {
		list-style: decimal;
		padding-inline-start: 1.5rem;
	}

	button {
		border: 1px solid hsl(var(--border));
		padding: 0.25rem 0.5rem;
	}

	[aria-current='true'] {
		font-weight: bold;
	}

	.draft :global(.ProseMirror) {
		border: 1px solid hsl(var(--border));
		padding: 0.5rem;
	}

	.draft :global([data-authored-page-break]) {
		margin-block: 0.5rem;
		border-block-start: 1px dashed currentColor;
	}
</style>
