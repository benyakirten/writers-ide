<script lang="ts">
	import { listen } from '@tauri-apps/api/event';
	import type { Node } from 'prosemirror-model';
	import { onMount, tick } from 'svelte';
	import type { DropdownMenuGroup } from '@writers-ide/components';
	import { isMac } from '$lib/utils/misc';
	import ChapterEditor from './ChapterEditor.svelte';
	import PagedChapterTrial from './PagedChapterTrial.svelte';
	import ChapterPreview from './ChapterPreview.svelte';
	import IncrementalManuscriptEditor from './IncrementalManuscriptEditor.svelte';
	import ManuscriptMergeEditor from './ManuscriptMergeEditor.svelte';
	import { blankChapter, decodeChapter } from './document';
	import { attachNativeFileMenu, type NativeFileMenu } from './native-file-menu';
	import { mountProjectFileToolbar } from './project-file-toolbar';
	import type { InsertElementsSlot } from './insert-elements.svelte';
	import type { OutlineAction, OutlinePanel, ProjectOutlineSlot } from './project-outline.svelte';
	import {
		bodyIsDirty,
		checkProjectSave,
		closeProject,
		createProject,
		finishExit,
		newChapterId,
		openProject,
		readChapter,
		sameOutline,
		saveProject,
		type Chapter,
		type ChapterDraft,
		type ProjectOutline,
		type SaveCapture,
		type SaveReceipt,
	} from './project';

	type Operation = 'picker' | 'save' | 'check' | 'close' | 'manuscript-load';
	type CloseAction = 'project' | 'exit';
	type ManuscriptEntry = { chapters: readonly Chapter[]; bodies: ReadonlyMap<string, Node> };
	const {
		outlineSlot,
		elementsSlot,
		projectChapterEditor = false,
		manuscriptMergeTrial = false,
		manuscriptPaginationTrial = false,
		pagedChapterTrial = false,
		pagedNeighborTrial = false,
	}: {
		outlineSlot: ProjectOutlineSlot;
		elementsSlot: InsertElementsSlot;
		projectChapterEditor?: boolean;
		manuscriptMergeTrial?: boolean;
		manuscriptPaginationTrial?: boolean;
		pagedChapterTrial?: boolean;
		pagedNeighborTrial?: boolean;
	} = $props();

	let base = $state.raw<ProjectOutline>();
	let chapters = $state.raw<readonly Chapter[]>([]);
	let drafts = $state.raw<ReadonlyMap<string, ChapterDraft>>(new Map());
	let selectedId = $state<string>();
	let chapterError = $state('');
	let readGeneration = 0;
	let chapterReads = $state(0);
	let manuscriptReading = $state(false);
	let operation = $state<Operation>();
	let uncertain = $state.raw<SaveCapture>();
	let blocked = $state('');
	let notice = $state('');
	let problem = $state('');
	let composing = $state(false);
	let closePrompt = $state<CloseAction>();
	let closeDialog = $state<HTMLDialogElement>();
	let namingProject = $state(false);
	let projectTitle = $state('');
	let titleInput: HTMLInputElement | undefined = $state();
	let nativeFileMenu = $state.raw<NativeFileMenu>();
	let fileToolbar = $state.raw<ReturnType<typeof mountProjectFileToolbar>>();

	let renamingChapter = $state(false);
	let showPreview = $state(false);
	let manuscript = $state.raw<ManuscriptEntry>();
	let incremental = $state.raw<{ catalog: readonly Chapter[]; initialId: string }>();
	let incrementalEditor:
		| {
				navigateChapter(id: string, extend: boolean): void;
				addChapterAfter(id: string, chapter: Chapter): void;
				renameChapter(id: string, title: string): void;
				moveChapter(sourceId: string, destinationId: string, placement: 'before' | 'after'): void;
		  }
		| undefined = $state();
	let manuscriptCurrentId = $state<string>();
	let pagedEditor: { navigateChapter(id: string): boolean } | undefined = $state();
	let pagedCurrentId = $state<string>();
	let pagedOpeningChapter = $state.raw<Chapter>();

	const outlinePanel = $derived(outlineSlot.panel);
	const onOutlineAction = $derived(outlineActions(outlinePanel, base));

	const selectedIndex = $derived(chapters.findIndex((chapter) => chapter.id === selectedId));
	const selectedChapter = $derived(chapters[selectedIndex] ?? pagedOpeningChapter);
	const pagedCurrentChapter = $derived(chapters.find((chapter) => chapter.id === pagedCurrentId));
	const selectedDraft = $derived(selectedId ? drafts.get(selectedId) : undefined);
	const liveIds = $derived(new Set(chapters.map(({ id }) => id)));
	const dirtyBodies = $derived.by(() => {
		const changed = new Map<string, Node>();
		for (const [id, draft] of drafts) {
			if (liveIds.has(id) && bodyIsDirty(draft)) {
				changed.set(id, draft.doc);
			}
		}
		return changed;
	});
	const dirty = $derived(
		Boolean(base && (!sameOutline(chapters, base.chapters) || dirtyBodies.size)),
	);
	const outlineLocked = $derived(
		composing || !!closePrompt || operation === 'close' || operation === 'manuscript-load',
	);
	const incrementalNavigationLocked = $derived(
		composing || !!operation || !!uncertain || !!closePrompt,
	);
	const incrementalOrganizationLocked = $derived(manuscriptReading || !manuscriptCurrentId);
	const navigationLocked = $derived(
		composing || (!!outlinePanel && renamingChapter) || operation === 'manuscript-load',
	);
	const canEnterManuscript = $derived(
		manuscriptMergeTrial &&
			!pagedChapterTrial &&
			!!base &&
			!!selectedDraft &&
			!manuscript &&
			chapters.length <= 2 &&
			!dirty &&
			!operation &&
			!navigationLocked &&
			!chapterReads &&
			!closePrompt &&
			!uncertain &&
			!blocked,
	);

	const canPick = $derived(!base && !operation && !namingProject);
	const canSave = $derived(
		!!base &&
			dirty &&
			!navigationLocked &&
			!operation &&
			!manuscriptReading &&
			!uncertain &&
			!blocked &&
			!closePrompt,
	);
	const canClose = $derived(
		!!base && !operation && !manuscriptReading && !(incremental && composing) && !closePrompt,
	);
	const fileKeys = { new: 'n', open: 'o', save: 's', close: 'k' } as const;
	type FileAction = keyof typeof fileKeys;
	const fileShortcuts = new Map<string, string>(
		Object.entries(fileKeys).map(([action, key]) => [key, action]),
	);

	function shortcutLabel(action: FileAction): string {
		const modifier = isMac() ? '⌘' : 'Ctrl+';
		return modifier + fileKeys[action].toUpperCase();
	}

	function fileItem(action: FileAction, label: string, enabled: boolean) {
		return {
			id: action,
			label,
			shortcut: shortcutLabel(action),
			disabled: !enabled,
			onselect: () => handleFileAction(action),
		};
	}

	const openItem = $derived(fileItem('open', 'Open Project…', canPick));
	const closeItem = $derived(fileItem('close', 'Close Project', canClose));
	const fileGroups = $derived<DropdownMenuGroup[]>([
		{ items: [fileItem('new', 'New Project…', canPick), openItem] },
		{ items: [fileItem('save', 'Save Project', canSave), closeItem] },
	]);
	const outlineMenu = $derived<DropdownMenuGroup[]>([{ items: [openItem, closeItem] }]);

	function errorText(error: unknown): string {
		return error instanceof Error ? error.message : String(error);
	}

	function clearFeedback(): void {
		problem = '';
		notice = '';
	}

	function putDraft(id: string, draft: ChapterDraft): void {
		const updated = new Map(drafts);
		updated.set(id, draft);
		drafts = updated;
	}

	async function selectChapter(id: string): Promise<void> {
		if (!base || navigationLocked || operation === 'close') {
			return;
		}
		const request = ++readGeneration;
		selectedId = id;
		pagedOpeningChapter = pagedNeighborTrial
			? chapters.find((chapter) => chapter.id === id)
			: undefined;
		pagedCurrentId = undefined;
		chapterError = '';
		if (drafts.has(id)) {
			return;
		}
		chapterReads++;
		try {
			const document = await readChapter(id);
			if (request !== readGeneration) {
				return;
			}
			const doc = decodeChapter(document);
			putDraft(id, { doc, saved: doc });
		} catch (error) {
			if (request === readGeneration) {
				chapterError = `Could not load this chapter: ${errorText(error)}`;
			}
		} finally {
			chapterReads--;
		}
	}

	async function beginNewProject(): Promise<void> {
		if (!canPick) {
			return;
		}
		clearFeedback();
		namingProject = true;
		await tick();
		titleInput?.focus();
	}

	async function pickProject(action: 'create' | 'open'): Promise<void> {
		const canCreate = !operation && !base && namingProject && !!projectTitle.trim();
		if (action === 'create' ? !canCreate : !canPick) {
			return;
		}
		operation = 'picker';
		clearFeedback();
		try {
			const result =
				action === 'create' ? await createProject(projectTitle.trim()) : await openProject();
			if (!result) {
				return;
			}
			base = result;
			chapters = result.chapters;
			namingProject = false;
			projectTitle = '';
			const first = chapters[0];
			if (first && (projectChapterEditor || manuscriptMergeTrial || pagedChapterTrial)) {
				void selectChapter(first.id);
			} else if (first) {
				incremental = { catalog: result.chapters, initialId: first.id };
			}
		} catch (error) {
			const verb = action === 'create' ? 'create' : 'open';
			problem = `Could not ${verb} the project: ${errorText(error)}`;
		} finally {
			operation = undefined;
		}
	}

	function showPagedChapter(openingId: string, currentId: string): void {
		if (selectedId === openingId && liveIds.has(currentId)) {
			pagedCurrentId = currentId;
		}
	}

	function addChapter(): void {
		if (navigationLocked) {
			return;
		}
		const id = newChapterId();
		chapters = [...chapters, { id, title: `Chapter ${chapters.length + 1}` }];
		putDraft(id, { doc: blankChapter(), saved: null });
		void selectChapter(id);
	}

	function outlineActions(panel: OutlinePanel | undefined, project: ProjectOutline | undefined) {
		return (action: OutlineAction) => {
			if (!panel || panel !== outlineSlot.panel || !project || project !== base || manuscript) {
				return;
			}
			if (action.kind === 'cancel-rename') {
				renamingChapter = false;
				return;
			}
			if (incremental) {
				handleIncrementalOutlineAction(action);
				return;
			}
			if (outlineLocked) {
				return;
			}
			if (action.kind === 'rename') {
				applyChapterName(action.id, action.title);
				return;
			}
			if (renamingChapter) {
				return;
			}
			switch (action.kind) {
				case 'navigate':
					if (
						liveIds.has(action.id) &&
						!(pagedNeighborTrial && pagedEditor?.navigateChapter(action.id))
					) {
						void selectChapter(action.id);
					}
					break;
				case 'add':
					addChapter();
					break;
				case 'begin-rename':
					if (action.id === selectedId && liveIds.has(action.id)) {
						renamingChapter = true;
					}
					break;
				case 'move':
					if (action.id === selectedId) {
						moveChapter(action.direction);
					}
					break;
			}
		};
	}

	function handleIncrementalOutlineAction(action: OutlineAction): void {
		const editor = incrementalEditor;
		if (!editor || incrementalNavigationLocked) {
			return;
		}
		if (action.kind === 'navigate') {
			if (!renamingChapter && liveIds.has(action.id)) {
				editor.navigateChapter(action.id, action.extend);
			}
			return;
		}
		const currentId = manuscriptCurrentId;
		if (incrementalOrganizationLocked || !currentId || !liveIds.has(currentId)) {
			return;
		}
		if (action.kind === 'rename') {
			const title = action.title.trim();
			if (renamingChapter && action.id === currentId && title) {
				renamingChapter = false;
				const current = chapters.find(({ id }) => id === currentId);
				if (current?.title !== title) {
					editor.renameChapter(currentId, title);
				}
			}
			return;
		}
		if (renamingChapter) {
			return;
		}
		if (action.kind === 'add') {
			const chapter = { id: newChapterId(), title: `Chapter ${chapters.length + 1}` };
			editor.addChapterAfter(currentId, chapter);
		} else if (action.kind === 'begin-rename' && action.id === currentId) {
			renamingChapter = true;
		} else if (action.kind === 'move' && action.id === currentId) {
			const index = chapters.findIndex(({ id }) => id === currentId);
			const destination = chapters[index + action.direction];
			if (destination) {
				editor.moveChapter(currentId, destination.id, action.direction < 0 ? 'before' : 'after');
			}
		} else if (action.kind === 'move-chapter') {
			const { sourceId, destinationId, placement } = action;
			const source = chapters.findIndex(({ id }) => id === sourceId);
			const destination = chapters.findIndex(({ id }) => id === destinationId);
			const alreadyPlaced =
				placement === 'before' ? source + 1 === destination : source - 1 === destination;
			if (source >= 0 && destination >= 0 && !alreadyPlaced) {
				editor.moveChapter(sourceId, destinationId, placement);
			}
		}
	}

	function showManuscriptChapter(id: string): void {
		if (id !== manuscriptCurrentId) {
			renamingChapter = false;
			manuscriptCurrentId = id;
		}
	}

	function applyChapterName(id: string, name: string): void {
		const title = name.trim();
		if (!title || !renamingChapter || selectedChapter?.id !== id) {
			return;
		}
		chapters = chapters.map((chapter) => (chapter.id === id ? { id, title } : chapter));
		renamingChapter = false;
	}

	function moveChapter(offset: -1 | 1): void {
		const index = selectedIndex;
		const destination = index + offset;
		if (navigationLocked || index < 0 || destination < 0 || destination >= chapters.length) {
			return;
		}
		const order = [...chapters];
		[order[index], order[destination]] = [order[destination], order[index]];
		chapters = order;
	}

	function editChapter(id: string, doc: Node): void {
		const draft = drafts.get(id);
		if (id === selectedId && draft) {
			putDraft(id, { doc, saved: draft.saved });
		}
	}

	async function openManuscript(): Promise<void> {
		if (!canEnterManuscript) {
			return;
		}
		const outline = chapters;
		operation = 'manuscript-load';
		clearFeedback();
		try {
			const loaded = new Map(drafts);
			const bodies = new Map<string, Node>();
			for (const { id } of outline) {
				let draft = loaded.get(id);
				if (!draft) {
					const document = await readChapter(id);
					const doc = decodeChapter(document);
					draft = { doc, saved: doc };
					loaded.set(id, draft);
				}
				bodies.set(id, draft.doc);
			}
			drafts = loaded;
			manuscript = { chapters: outline, bodies };
		} catch (error) {
			problem = `Could not open the manuscript merge trial: ${errorText(error)}`;
		} finally {
			operation = undefined;
		}
	}

	async function loadManuscriptBody({ id }: Chapter): Promise<Node> {
		const saved = drafts.get(id)?.saved;
		if (saved) {
			return saved;
		}
		const document = await readChapter(id);
		return decodeChapter(document);
	}

	function admitManuscriptBody(id: string, doc: Node): void {
		putDraft(id, { doc, saved: doc });
	}

	function updatePagedBody(
		openingId: string,
		chapter: Chapter,
		doc: Node | undefined,
		precedingId?: string,
	): void {
		if (selectedId !== openingId || !base || operation === 'close') {
			return;
		}
		if (!doc) {
			chapters = chapters.filter(({ id }) => id !== chapter.id);
			return;
		}
		const existing = drafts.get(chapter.id);
		putDraft(chapter.id, { doc, saved: existing?.saved ?? null });
		if (!liveIds.has(chapter.id)) {
			const left = chapters.findIndex(({ id }) => id === precedingId);
			chapters = [...chapters.slice(0, left + 1), chapter, ...chapters.slice(left + 1)];
		}
	}

	function pagedNeighbor(id: string, referenceId: string, direction: 'before' | 'after') {
		const index = chapters.findIndex((chapter) => chapter.id === referenceId);
		const offset = direction === 'before' ? -1 : 1;
		const next = chapters[index + offset];
		if (!pagedNeighborTrial || index < 0 || !next) {
			return;
		}
		const generation = readGeneration;
		function canAdmit() {
			return (
				generation === readGeneration &&
				selectedId === id &&
				!!base &&
				!closePrompt &&
				operation !== 'close'
			);
		}
		return {
			id: next.id,
			canAdmit,
			async read() {
				const existing = drafts.get(next.id);
				if (existing) {
					return existing.doc;
				}
				const document = await readChapter(next.id);
				return canAdmit() ? decodeChapter(document) : null;
			},
			onLoaded(doc: Node) {
				if (canAdmit() && !drafts.has(next.id)) {
					admitManuscriptBody(next.id, doc);
				}
			},
			onChange(doc: Node | undefined, precedingId?: string) {
				if (!canAdmit()) {
					return;
				}
				updatePagedBody(id, next, doc, precedingId);
			},
		};
	}

	function editManuscript(outline: readonly Chapter[], bodies: ReadonlyMap<string, Node>): void {
		const updated = new Map(drafts);
		for (const [id, doc] of bodies) {
			const saved = updated.get(id)?.saved ?? null;
			updated.set(id, { doc, saved });
		}
		drafts = updated;
		chapters = outline;
	}

	function recordReceipt(capture: SaveCapture, receipt: SaveReceipt): void {
		if (!base) {
			return;
		}
		base = { ...base, commit: receipt.commit, chapters: capture.chapters };
		const updated = new Map(drafts);
		for (const [id, saved] of capture.bodies) {
			const live = updated.get(id);
			if (live) {
				updated.set(id, { doc: live.doc, saved });
			}
		}
		for (const id of capture.retiredChapterIds) {
			const live = updated.get(id);
			if (live) {
				// Undo can restore a retired chapter while this save is running or after it commits.
				updated.set(id, { doc: live.doc, saved: null });
			}
		}
		drafts = updated;
		uncertain = undefined;
		clearFeedback();

		if (!receipt.visibleFilesCurrent || !receipt.indexCurrent) {
			const stale =
				!receipt.visibleFilesCurrent && !receipt.indexCurrent
					? 'the visible chapter files and the Git staging index are out of date'
					: !receipt.visibleFilesCurrent
						? 'the visible chapter files are out of date'
						: 'the Git staging index is out of date';
			blocked = `The save committed, but ${stale}. Further saves are blocked.`;
		}
	}

	async function save(): Promise<void> {
		if (!base || !canSave) {
			return;
		}
		const retired =
			manuscript || incremental || pagedNeighborTrial
				? base.chapters.filter(({ id }) => !liveIds.has(id))
				: [];
		const capture: SaveCapture = {
			attempt: crypto.randomUUID(),
			baseCommit: base.commit,
			chapters,
			bodies: dirtyBodies,
			retiredChapterIds: retired.map(({ id }) => id),
		};
		operation = 'save';
		clearFeedback();
		try {
			const receipt = await saveProject(capture);
			recordReceipt(capture, receipt);
		} catch (error) {
			uncertain = capture;
			clearFeedback();
			problem = `Could not confirm Save: ${errorText(error)} Your working draft is still open.`;
		} finally {
			operation = undefined;
		}
	}

	function handleFileAction(action: unknown): void {
		switch (action) {
			case 'new':
				void beginNewProject();
				break;
			case 'open':
				void pickProject('open');
				break;
			case 'save':
				void save();
				break;
			case 'close':
				closeFromFile();
				break;
		}
	}

	function fileShortcut(event: KeyboardEvent): void {
		if (nativeFileMenu) {
			return;
		}
		const modifier = isMac() ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
		if (
			!modifier ||
			event.altKey ||
			event.shiftKey ||
			event.defaultPrevented ||
			event.isComposing
		) {
			return;
		}
		const action = fileShortcuts.get(event.key.toLowerCase());
		if (!action) {
			return;
		}
		event.preventDefault();
		if (!event.repeat) {
			handleFileAction(action);
		}
	}

	async function checkSave(): Promise<void> {
		const capture = uncertain;
		if (!capture || operation || manuscriptReading || (incremental && composing) || closePrompt) {
			return;
		}
		operation = 'check';
		clearFeedback();
		try {
			const receipt = await checkProjectSave(capture);
			if (receipt === null) {
				uncertain = undefined;
				notice = 'The save did not commit. You can try Save again.';
			} else {
				recordReceipt(capture, receipt);
			}
		} catch (error) {
			clearFeedback();
			problem = `Could not check Save: ${errorText(error)} Your working draft is still open.`;
		} finally {
			operation = undefined;
		}
	}

	function closeFromFile(): void {
		if (canClose) {
			requestClose('project');
		}
	}

	function requestClose(action: CloseAction): void {
		if (manuscriptReading || (incremental && composing)) {
			notice = manuscriptReading
				? 'Wait for the chapter read to finish before closing.'
				: 'Finish entering text before closing.';
			return;
		}
		if (operation) {
			if (operation === 'save' || operation === 'check') {
				notice = 'Wait for Save or Check Save to finish before closing.';
			} else if (operation === 'picker') {
				notice = 'Finish choosing a folder before closing.';
			}
			return;
		}
		if (!base) {
			return;
		}
		if (closePrompt) {
			if (action === 'exit') {
				closePrompt = 'exit';
			}
			return;
		}
		if (dirty || uncertain || navigationLocked) {
			closePrompt = action;
			return;
		}
		void performClose(action);
	}

	function dismissClosePrompt(): void {
		closeDialog?.close();
		closePrompt = undefined;
	}

	async function performClose(action: CloseAction): Promise<void> {
		if (!base || operation || manuscriptReading || (incremental && composing)) {
			return;
		}
		operation = 'close';
		dismissClosePrompt();
		clearFeedback();
		try {
			await closeProject();
			readGeneration++;
			base = undefined;
			chapters = [];
			drafts = new Map();
			selectedId = undefined;
			pagedOpeningChapter = undefined;
			pagedCurrentId = undefined;
			chapterError = '';
			uncertain = undefined;
			blocked = '';
			composing = false;
			renamingChapter = false;
			showPreview = false;
			manuscript = undefined;
			incremental = undefined;
			manuscriptCurrentId = undefined;
			if (action === 'exit') {
				await finishExit();
			}
		} catch (error) {
			problem = `Could not ${base ? 'close the project' : 'finish exiting'}: ${errorText(error)}`;
		} finally {
			operation = undefined;
		}
	}

	$effect(() => {
		if (closePrompt && closeDialog && !closeDialog.open) {
			closeDialog.showModal();
		}
	});

	$effect(() => {
		if (!outlinePanel) {
			renamingChapter = false;
		}
	});

	$effect(() => {
		nativeFileMenu?.update({ pick: canPick, save: canSave, close: canClose });
	});

	function showFileToolbar(): void {
		fileToolbar = mountProjectFileToolbar(() => fileGroups);
	}

	function finishNativeMenuStartup(ready: boolean): void {
		if (!ready) {
			nativeFileMenu?.dispose();
			nativeFileMenu = undefined;
			showFileToolbar();
		}
	}

	onMount(() => {
		const disconnectOutline = outlineSlot.connect(() => ({
			projectLoaded: !!base,
			projectMenu: outlineMenu,
			chapters,
			currentId: incremental ? manuscriptCurrentId : (pagedCurrentChapter?.id ?? selectedId),
			locked: !base || !!manuscript || (incremental ? incrementalNavigationLocked : outlineLocked),
			organize: !!base && !manuscript && !pagedNeighborTrial,
			canDrag: !!incremental,
			canExtendSelection: !!incremental,
			organizationLocked: !!incremental && incrementalOrganizationLocked,
			renaming: renamingChapter,
			onAction: onOutlineAction,
		}));
		if (Reflect.get(window, '__writersIdeNativeProjectFileMenu') === true) {
			nativeFileMenu = attachNativeFileMenu(handleFileAction, finishNativeMenuStartup);
		} else {
			showFileToolbar();
		}
		let stopped = false;
		let unlisten: (() => void) | undefined;
		void listen('local-project-exit-requested', () => {
			requestClose('exit');
		})
			.then((stop) => {
				if (stopped) {
					stop();
				} else {
					unlisten = stop;
				}
			})
			.catch((error: unknown) => {
				if (!stopped) {
					problem = `Could not listen for window close requests: ${errorText(error)}`;
				}
			});
		return () => {
			stopped = true;
			disconnectOutline();
			unlisten?.();
			nativeFileMenu?.dispose();
			fileToolbar?.dispose();
		};
	});
</script>

<svelte:window onkeydown={fileShortcut} />

{#snippet restoreFile()}
	{#if fileToolbar && !fileToolbar.visible}
		<button type="button" onclick={fileToolbar.restore}>Restore File Toolbar</button>
	{/if}
{/snippet}

<section class="workspace" aria-label="Local project workspace" inert={operation === 'close'}>
	<div class="project-main">
		{#if base}
			<header aria-label="Open project">
				<h1>{base.title}</h1>
				<p role="status">
					{#if operation === 'save'}Saving…
					{:else if operation === 'check'}Checking Save…
					{:else if uncertain}The last save is unconfirmed.
					{:else if dirty}There are unsaved edits.
					{:else}There are no unsaved edits.
					{/if}
				</p>
				{@render restoreFile()}
			</header>
		{/if}
		<div class="workspace-content" class:main-surface={!!incremental || pagedChapterTrial || !base}>
			{#if !base}
				<div class="empty-state">
					<h1>No project open</h1>
					{#if namingProject}
						<form
							onsubmit={(event) => {
								event.preventDefault();
								void pickProject('create');
							}}
						>
							<label
								>Project title <input
									bind:this={titleInput}
									bind:value={projectTitle}
									required
									disabled={!!operation}
								/></label
							>
							<p>The project will be created in a new folder inside the folder you choose.</p>
							<div class="actions">
								<button type="submit" disabled={!!operation || !projectTitle.trim()}
									>Choose Parent Folder</button
								>
								<button type="button" disabled={!!operation} onclick={() => (namingProject = false)}
									>Cancel</button
								>
							</div>
						</form>
					{:else}
						<div class="actions">
							<button type="button" disabled={!canPick} onclick={beginNewProject}
								>New Project</button
							>
							<button type="button" disabled={!canPick} onclick={() => handleFileAction('open')}>
								Open Project
							</button>
							{@render restoreFile()}
						</div>
					{/if}
				</div>
			{:else}
				{#if uncertain}
					<button
						type="button"
						onclick={checkSave}
						disabled={!!operation || manuscriptReading || (!!incremental && composing)}
						>Check Save</button
					>
				{/if}
				{#if manuscriptMergeTrial && !pagedChapterTrial && !manuscript && !incremental}
					<button type="button" onclick={openManuscript} disabled={!canEnterManuscript}
						>Open Manuscript Merge Trial</button
					>
				{/if}
				{#if blocked}<p role="alert">{blocked}</p>{/if}
			{/if}

			{#if notice}<p role="status">{notice}</p>{/if}
			{#if problem}<p role="alert">{problem}</p>{/if}

			{#if manuscript}
				<section class="writing" aria-label="Manuscript merge trial">
					<h2>Manuscript merge trial</h2>
					<p>Delete the chapter boundary to merge chapters. Undo restores it.</p>
					<p>The opening paragraph can show one automatic page gap. The gap is not saved.</p>
					<ol aria-label="Manuscript chapter order">
						{#each chapters as chapter (chapter.id)}
							<li>{chapter.title}</li>
						{/each}
					</ol>
					<ManuscriptMergeEditor
						initialChapters={manuscript.chapters}
						initialBodies={manuscript.bodies}
						onEdit={editManuscript}
						onComposition={(active) => (composing = active)}
					/>
				</section>
			{:else if incremental}
				<section class="writing manuscript" aria-label="Manuscript editor">
					<IncrementalManuscriptEditor
						bind:this={incrementalEditor}
						catalog={incremental.catalog}
						initialId={incremental.initialId}
						loadBody={loadManuscriptBody}
						onLoaded={admitManuscriptBody}
						onEdit={editManuscript}
						onReading={(active) => (manuscriptReading = active)}
						onComposition={(active) => (composing = active)}
						onCurrentChapter={showManuscriptChapter}
						fill
						navigationDisabled={incrementalNavigationLocked}
						paginationTrial={manuscriptPaginationTrial}
					/>
				</section>
			{:else if operation === 'manuscript-load'}
				<p role="status">Loading the manuscript…</p>
			{:else if base}
				{#if manuscriptMergeTrial && !pagedChapterTrial && chapters.length > 2}
					<p>The manuscript merge trial supports projects with one or two saved chapters.</p>
				{/if}
				<section class="writing" class:manuscript={pagedChapterTrial} aria-label="Chapter editor">
					{#if selectedChapter}
						{@const id = selectedChapter.id}
						<h2>{(pagedCurrentChapter ?? selectedChapter).title}</h2>
						{#if selectedDraft && pagedChapterTrial}
							{#key id}
								{@const openingChapter = selectedChapter}
								<PagedChapterTrial
									bind:this={pagedEditor}
									title={selectedChapter.title}
									doc={selectedDraft.doc}
									chapterId={id}
									adjacentChapter={pagedNeighborTrial
										? (referenceId, direction) => pagedNeighbor(id, referenceId, direction)
										: undefined}
									onOpeningChange={(doc, precedingId) =>
										updatePagedBody(id, openingChapter, doc, precedingId)}
									onComposition={(active) => (composing = active)}
									onCurrentChapter={pagedNeighborTrial
										? (currentId) => showPagedChapter(id, currentId)
										: undefined}
								/>
							{/key}
						{:else if selectedDraft}
							{#key id}
								<ChapterEditor
									{elementsSlot}
									doc={selectedDraft.doc}
									onEdit={(doc) => editChapter(id, doc)}
									onComposition={(active) => (composing = active)}
								/>
							{/key}
							<div class="actions">
								<button
									type="button"
									aria-expanded={showPreview}
									onclick={() => (showPreview = !showPreview)}
								>
									{showPreview ? 'Hide Page Preview' : 'Show Page Preview'}
								</button>
							</div>
							{#if showPreview}<ChapterPreview {id} doc={selectedDraft.doc} />{/if}
						{:else if chapterError}
							<p role="alert">{chapterError}</p>
							<button type="button" onclick={() => selectChapter(id)}>Retry Chapter</button>
						{:else}
							<p role="status">Loading chapter…</p>
						{/if}
					{:else}
						<p>Add a chapter to start writing.</p>
					{/if}
				</section>
			{/if}
		</div>
	</div>

	{#if closePrompt}
		{@const action = closePrompt}
		<dialog
			bind:this={closeDialog}
			aria-label="Unsaved edits"
			oncancel={(event) => {
				event.preventDefault();
				dismissClosePrompt();
			}}
		>
			<h2>Close with unsaved edits?</h2>
			<p>Stay open to keep working. Discarding edits cannot be undone.</p>
			{#if uncertain}<p>The last save is unconfirmed. Stay open to check it.</p>{/if}
			<div class="actions">
				<button type="button" onclick={dismissClosePrompt}>Stay Open</button>
				<button type="button" onclick={() => performClose(action)}>Discard Unsaved Edits</button>
			</div>
		</dialog>
	{/if}
</section>

<style>
	.workspace,
	.project-main {
		display: flex;
		flex: 1;
		min-height: 0;
		min-width: 0;
	}

	.project-main {
		flex-direction: column;
	}

	header {
		flex: none;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0 1rem;
		padding: 0.5rem 1rem;
		border-block-end: 1px solid hsl(var(--border));
	}

	.workspace-content {
		flex: 1;
		min-height: 0;
		overflow: auto;
		padding: 1rem;
	}

	.workspace-content.main-surface {
		display: flex;
		flex-direction: column;
		padding: 0;
	}

	.empty-state {
		flex: 1;
		display: grid;
		align-content: center;
		justify-items: center;
		padding: 1rem;
	}

	.empty-state form {
		width: min(100%, 24rem);
	}

	.main-surface > :is(button, p) {
		align-self: flex-start;
		margin: 0.5rem 1rem;
	}

	h1 {
		font-size: 1.5rem;
		font-weight: bold;
		overflow-wrap: anywhere;
	}

	h2 {
		font-size: 1.15rem;
		font-weight: bold;
		overflow-wrap: anywhere;
	}

	p {
		margin-block: 0.5rem;
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		margin-block: 0.5rem;
	}

	.writing.manuscript {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}

	.writing {
		min-width: 0;
	}

	button,
	input {
		border: 1px solid hsl(var(--border));
		border-radius: 0.25rem;
		padding: 0.3rem 0.6rem;
	}

	button:disabled {
		opacity: 0.55;
	}

	input {
		display: block;
		max-width: 100%;
	}

	dialog {
		max-width: min(28rem, calc(100% - 2rem));
		margin: auto;
		padding: 1rem;
		border: 1px solid hsl(var(--border));
		border-radius: 0.4rem;
		background: hsl(var(--background));
		color: hsl(var(--foreground));
	}

	dialog::backdrop {
		background: rgb(0 0 0 / 45%);
	}
</style>
