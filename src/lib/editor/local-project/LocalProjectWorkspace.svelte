<script lang="ts">
	import { listen } from '@tauri-apps/api/event';
	import type { Node } from 'prosemirror-model';
	import { onMount, tick, untrack } from 'svelte';
	import type { DropdownMenuGroup } from '@writers-ide/components';
	import { isMac } from '$lib/utils/misc';
	import ToastManager from '$lib/services/toaster.svelte';
	import ChapterEditor from './ChapterEditor.svelte';
	import PagedChapterTrial from './PagedChapterTrial.svelte';
	import type { ProjectRevisionHistorySlot } from './revision-history/project-revision-history.svelte';
	import type { WorkspaceSettingsSlot } from '../workspace-settings.svelte';
	import ChapterPreview from './ChapterPreview.svelte';
	import HistoryPreviewDialog from './revision-history/HistoryPreviewDialog.svelte';
	import IncrementalManuscriptEditor from './IncrementalManuscriptEditor.svelte';
	import ManuscriptMergeEditor from './ManuscriptMergeEditor.svelte';
	import { blankChapter, decodeChapter } from './document';
	import { createCaptureState } from './capture-state';
	import { workspaceOperations, type FixtureWriter } from './workspace-operations';
	import { openCaptureFixture } from './content-capture';
	import type {
		AuthoredEndpoint,
		AuthoredSelection,
		HistoryCaret,
	} from './paged-chapter-endpoints';
	import { attachNativeFileMenu, type NativeFileMenu } from './file-menu/native-file-menu';
	import { mountProjectFileToolbar } from './file-menu/project-file-toolbar';
	import type { ProjectFileUpdateSlot } from './file-updates/project-file-updates';
	import type { InsertElementsSlot } from './insert-elements/insert-elements.svelte';
	import type {
		OutlineAction,
		OutlinePanel,
		OutlinePosition,
		ProjectOutlineSlot,
	} from './outline/project-outline.svelte';
	import {
		bodyIsDirty,
		newChapterId,
		sameOutline,
		type Chapter,
		type ChapterDraft,
		type HistoryDirection,
		type HistoryPreview,
		type HistoryRevision,
		type HistoryVisit,
		type ProjectOutline,
		type SaveCapture,
		type SaveReceipt,
	} from './project';

	type Operation =
		| 'picker'
		| 'save'
		| 'check'
		| 'close'
		| 'manuscript-load'
		| 'file-update-settings';
	type CloseAction = 'project' | 'exit';
	type FileUpdatePanel = NonNullable<ProjectFileUpdateSlot['panel']>;
	type FileUpdateGrant = { panel: FileUpdatePanel; requestUpdate: () => void };
	type ManuscriptEntry = { chapters: readonly Chapter[]; bodies: ReadonlyMap<string, Node> };
	const {
		fixtureWriter,
		outlineSlot,
		elementsSlot,
		fileUpdateSlot,
		revisionHistorySlot,
		settingsSlot,
		projectChapterEditor = false,
		manuscriptMergeTrial = false,
		manuscriptPaginationTrial = false,
		pagedChapterTrial = false,
		pagedNeighborTrial = false,
		gitUndoTrial = false,
		boundedPageTrial = false,
		desktopProject = false,
	}: {
		fixtureWriter?: FixtureWriter;
		outlineSlot: ProjectOutlineSlot;
		elementsSlot: InsertElementsSlot;
		fileUpdateSlot?: ProjectFileUpdateSlot;
		revisionHistorySlot?: ProjectRevisionHistorySlot;
		settingsSlot?: WorkspaceSettingsSlot;
		projectChapterEditor?: boolean;
		manuscriptMergeTrial?: boolean;
		manuscriptPaginationTrial?: boolean;
		pagedChapterTrial?: boolean;
		pagedNeighborTrial?: boolean;
		gitUndoTrial?: boolean;
		boundedPageTrial?: boolean;
		desktopProject?: boolean;
	} = $props();

	// A mounted workspace stays bound to one writer for its entire lifetime.
	const writer = untrack(() => fixtureWriter);
	const {
		checkProjectSave,
		closeProject,
		createProject,
		finishExit,
		moveProjectHistory,
		openProject,
		previewProjectHistory,
		readChapter,
		readFileUpdateInterval,
		readProjectHistory,
		recordProjectHistory,
		saveProject,
		saveProjectHistory,
		setFileUpdateInterval,
	} = workspaceOperations(writer);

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
	let uncertainHistoryCommit: string | undefined;
	const DEFAULT_FILE_UPDATE_SECONDS = 30;
	const MAX_FILE_UPDATE_SECONDS = 3_600;
	let fileUpdateInterval = $state<number | null>(null);
	let automaticFileUpdates = $state(false);
	let fileUpdateSeconds = $state<number | undefined>(DEFAULT_FILE_UPDATE_SECONDS);
	let fileUpdateSettingsError = $state('');
	let automaticUpdatesPaused = $state(false);
	let pluginFileUpdateGrant = $state.raw<FileUpdateGrant>();
	const pluginFileUpdatePanel = $derived(fileUpdateSlot?.panel);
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
	let pagedEditor:
		| {
				navigateChapter(id: string): boolean;
				navigateToBoundary(edge: 'start' | 'end', newlyOpened?: boolean): void;
				loadedChapterIds(): readonly string[];
				captureRevisionSelection(): AuthoredSelection | undefined;
				restoreRevisionSelection(
					saved?: AuthoredSelection,
					from?: AuthoredEndpoint,
					to?: AuthoredEndpoint,
				): boolean;
		  }
		| undefined = $state();
	let pagedViewVersion = $state(0);
	let pagedCurrentId = $state<string>();
	let outlinePosition = $state.raw<OutlinePosition>();
	const liveIds = $derived(new Set(chapters.map(({ id }) => id)));
	const visiblePosition = $derived(
		outlinePosition && liveIds.has(outlinePosition.chapterId) ? outlinePosition : undefined,
	);
	let pagedOpeningChapter = $state.raw<Chapter>();

	const RECORD_IDLE_MS = 350;
	const RECORD_MAX_MS = 2_000;
	let historyTail = Promise.resolve();
	let contentCapture: ReturnType<typeof openCaptureFixture>;
	let recordTimer: number | undefined;
	let recordStarted: number | undefined;
	let pendingHistoryCaret: HistoryCaret | undefined;
	let previewCommit = $state<string>();
	let revisionPreview = $state.raw<HistoryPreview>();
	let revisionPreviewDoc = $state.raw<Node>();
	let revisionPreviewPending = $state(false);
	let revisionPreviewError = $state('');
	let previewGeneration = 0;
	let recording = $state(0);
	let historyTransitions = $state(0);
	let historyFault = $state('');
	let historyCurrent = $state('');
	let capturedOutline = $state.raw<readonly Chapter[]>([]);
	let historyOpen = $state(false);
	let historyRevisions = $state.raw<readonly HistoryRevision[]>([]);
	let historyListError = $state('');
	let historyListPending = false;
	const historyNavigationLocked = $derived(
		gitUndoTrial && (!!historyTransitions || !!historyFault || !!blocked),
	);
	const historyStepLocked = $derived(
		!!historyFault || !!operation || !!uncertain || !!blocked || composing || !!closePrompt,
	);
	const historyControlsLocked = $derived(
		historyStepLocked || historyNavigationLocked || !!previewCommit,
	);

	const outlinePanel = $derived(outlineSlot.panel);
	const onOutlineAction = $derived(outlineActions(outlinePanel, base));

	const selectedIndex = $derived(chapters.findIndex((chapter) => chapter.id === selectedId));
	const outlineCurrentId = $derived(
		gitUndoTrial ? (visiblePosition?.chapterId ?? pagedCurrentId ?? selectedId) : selectedId,
	);
	const selectedChapter = $derived(chapters[selectedIndex] ?? pagedOpeningChapter);
	const pagedCurrentChapter = $derived(chapters.find((chapter) => chapter.id === pagedCurrentId));
	const selectedDraft = $derived(selectedId ? drafts.get(selectedId) : undefined);
	const dirtyBodies = $derived.by(() => {
		const changed = new Map<string, Node>();
		for (const [id, draft] of drafts) {
			if (liveIds.has(id) && bodyIsDirty(draft)) {
				changed.set(id, draft.doc);
			}
		}
		return changed;
	});
	const historyPending = $derived(
		Boolean(
			recording || historyFault || !sameOutline(chapters, capturedOutline) || dirtyBodies.size,
		),
	);
	const dirty = $derived(
		Boolean(
			base &&
			(gitUndoTrial
				? historyCurrent !== base.commit || historyPending
				: !sameOutline(chapters, base.chapters) || dirtyBodies.size),
		),
	);
	const outlineLocked = $derived(
		composing ||
			!!closePrompt ||
			historyNavigationLocked ||
			operation === 'close' ||
			operation === 'manuscript-load',
	);
	const incrementalNavigationLocked = $derived(
		composing || !!operation || !!uncertain || !!closePrompt,
	);
	const incrementalOrganizationLocked = $derived(manuscriptReading || !manuscriptCurrentId);
	const navigationLocked = $derived(
		composing ||
			historyNavigationLocked ||
			(!!outlinePanel && renamingChapter) ||
			operation === 'manuscript-load',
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
			!previewCommit &&
			!navigationLocked &&
			!operation &&
			!manuscriptReading &&
			!uncertain &&
			!blocked &&
			!closePrompt,
	);
	const fileUpdateSettingsDisabled = $derived(
		!base || !!operation || !!historyTransitions || !!closePrompt,
	);
	const canClose = $derived(
		!!base &&
			!operation &&
			!manuscriptReading &&
			!historyTransitions &&
			!((incremental || gitUndoTrial) && composing) &&
			!closePrompt,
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
		{
			items: [
				fileItem('save', gitUndoTrial ? 'Update Project Files' : 'Save Project', canSave),
				closeItem,
			],
		},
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
		if (gitUndoTrial && base && selectedId && selectedId !== id) {
			await jumpInHistoryWorkspace(id);
			return;
		}
		if (!base || navigationLocked || operation === 'close') {
			return;
		}
		const request = ++readGeneration;
		selectedId = id;
		pagedOpeningChapter = pagedNeighborTrial
			? chapters.find((chapter) => chapter.id === id)
			: undefined;
		pagedCurrentId = undefined;
		outlinePosition = undefined;
		chapterError = '';
		if (drafts.has(id)) {
			return;
		}
		chapterReads++;
		try {
			const document = await readWorkspaceChapter(id);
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
			const { publishedCommit, ...outline } = result;
			base = gitUndoTrial ? { ...outline, commit: publishedCommit ?? outline.commit } : outline;
			chapters = outline.chapters;
			if (gitUndoTrial) {
				historyCurrent = result.commit;
				capturedOutline = result.chapters;
				if (writer) {
					contentCapture = createCaptureState(result, inProjectOrder);
					writer.observe(contentCapture);
				} else if (!desktopProject && Reflect.get(window, '__writersIdeLocalProjects') === true) {
					contentCapture = openCaptureFixture(result, inProjectOrder);
				}
				await loadFileUpdateSettings();
			}
			namingProject = false;
			projectTitle = '';
			const first = writer
				? chapters.find(({ id }) => id === writer.initialChapterId())
				: chapters[0];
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

	function showOutlinePosition(position: OutlinePosition): void {
		if (position.chapterId !== outlineCurrentId) {
			renamingChapter = false;
		}
		outlinePosition = position;
	}

	function addChapter(): void {
		if (navigationLocked || (gitUndoTrial && (operation || uncertain || previewCommit))) {
			return;
		}
		const id = newChapterId();
		const chapter = { id, title: `Chapter ${chapters.length + 1}` };
		if (gitUndoTrial) {
			const currentIndex = chapters.findIndex(({ id }) => id === outlineCurrentId);
			const insertion = currentIndex < 0 ? chapters.length : currentIndex + 1;
			const before = pagedEditor?.captureRevisionSelection()?.head;
			flushHistory();
			chapters = [...chapters.slice(0, insertion), chapter, ...chapters.slice(insertion)];
			putDraft(id, { doc: blankChapter(), saved: null });
			acceptContent();
			noteHistoryEdit({ before, after: { chapter: id, block: 0, offset: 0, affinity: 'after' } });
			flushHistory();
			void rebuildOrganizedHistoryChapter(id);
			return;
		}
		chapters = [...chapters, chapter];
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
					if (
						action.id === outlineCurrentId &&
						liveIds.has(action.id) &&
						(!gitUndoTrial || !historyControlsLocked)
					) {
						renamingChapter = true;
					}
					break;
				case 'move':
					if (action.id === outlineCurrentId) {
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
		if (
			!title ||
			!renamingChapter ||
			outlineCurrentId !== id ||
			(gitUndoTrial && (operation || uncertain || previewCommit))
		) {
			return;
		}
		renamingChapter = false;
		if (chapters.find((chapter) => chapter.id === id)?.title === title) {
			return;
		}
		if (gitUndoTrial) {
			flushHistory();
		}
		chapters = chapters.map((chapter) => (chapter.id === id ? { id, title } : chapter));
		if (gitUndoTrial) {
			acceptContent();
			flushHistory();
		}
	}

	async function rebuildOrganizedHistoryChapter(
		id: string,
		selection?: AuthoredSelection,
	): Promise<void> {
		showHistoryChapter(id);
		const version = pagedViewVersion;
		await tick();
		if (
			version === pagedViewVersion &&
			selectedId === id &&
			!pagedEditor?.restoreRevisionSelection(selection)
		) {
			pagedEditor?.navigateChapter(id);
		}
	}

	function moveChapter(offset: -1 | 1): void {
		const index = chapters.findIndex(({ id }) => id === outlineCurrentId);
		const destination = index + offset;
		if (
			navigationLocked ||
			index < 0 ||
			destination < 0 ||
			destination >= chapters.length ||
			(gitUndoTrial && (operation || uncertain || previewCommit))
		) {
			return;
		}
		const order = [...chapters];
		const current = order[index];
		[order[index], order[destination]] = [order[destination], current];
		if (gitUndoTrial) {
			const selection = pagedEditor?.captureRevisionSelection();
			flushHistory();
			chapters = order;
			acceptContent();
			flushHistory();
			void rebuildOrganizedHistoryChapter(current.id, selection);
			return;
		}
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
			scheduleHistoryRecord();
			return;
		}
		const existing = drafts.get(chapter.id);
		putDraft(chapter.id, { doc, saved: existing?.saved ?? null });
		if (!liveIds.has(chapter.id)) {
			const left = chapters.findIndex(({ id }) => id === precedingId);
			chapters = [...chapters.slice(0, left + 1), chapter, ...chapters.slice(left + 1)];
		}
		scheduleHistoryRecord();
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
				const document = await readWorkspaceChapter(
					next.id,
					() => !historyNavigationLocked && canAdmit(),
				);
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

	// The native session admits one operation at a time, including lazy reads.
	function inProjectOrder<T>(run: () => Promise<T>): Promise<T> {
		const result = historyTail.then(run);
		historyTail = result.then(
			() => undefined,
			() => undefined,
		);
		return result;
	}

	function readWorkspaceChapter(id: string, valid = () => true): Promise<string> {
		if (!gitUndoTrial) {
			return readChapter(id);
		}
		return inProjectOrder(() => {
			if (historyFault || !valid()) {
				return Promise.reject(new Error('The chapter request is no longer current.'));
			}
			return readChapter(id);
		});
	}

	function stopRecordingTimer(): void {
		window.clearTimeout(recordTimer);
		recordTimer = undefined;
		recordStarted = undefined;
	}

	function scheduleHistoryRecord(): void {
		if (!gitUndoTrial || !base || historyFault || blocked || uncertain || closePrompt) {
			return;
		}
		window.clearTimeout(recordTimer);
		if (composing || operation === 'close' || operation === 'check' || historyTransitions) {
			return;
		}
		// Only the isolated fixture can replace the idle timer with a checkpoint barrier.
		if (writer?.holdRecording?.(flushHistory)) {
			return;
		}
		const now = performance.now();
		recordStarted ??= now;
		const delay = Math.max(0, Math.min(RECORD_IDLE_MS, recordStarted + RECORD_MAX_MS - now));
		recordTimer = window.setTimeout(flushHistory, delay);
	}

	function noteHistoryEdit(caret: HistoryCaret): void {
		pendingHistoryCaret = pendingHistoryCaret
			? { ...pendingHistoryCaret, after: caret.after }
			: caret;
	}

	function acceptContent(): void {
		if (!composing) {
			contentCapture?.accept(chapters, dirtyBodies);
		}
	}

	function captureHistory() {
		stopRecordingTimer();
		const caret = pendingHistoryCaret;
		pendingHistoryCaret = undefined;
		const bodies = dirtyBodies;
		if (!bodies.size && sameOutline(chapters, capturedOutline)) {
			return;
		}
		const retired = capturedOutline.filter(({ id }) => !liveIds.has(id));
		const retiredChapterIds = retired.map(({ id }) => id);
		const updated = new Map(drafts);
		for (const [id, doc] of bodies) {
			updated.set(id, { doc, saved: doc });
		}
		for (const id of retiredChapterIds) {
			updated.delete(id);
		}
		// Advance the captured baseline now so new input during the write forms a separate burst.
		// On a failed or lost reply the editor is frozen, not treated as having a usable baseline.
		drafts = updated;
		capturedOutline = chapters;
		recording++;
		const sequence = contentCapture?.submit(bodies, retiredChapterIds);
		return { chapters, bodies, retiredChapterIds, caret, sequence };
	}

	function blockHistory(action: string, error: unknown): void {
		contentCapture?.stop();
		stopRecordingTimer();
		historyFault = `${action}: ${errorText(error)} The draft is still visible. Close and reopen the project before editing again.`;
	}

	async function writeHistory(
		capture: NonNullable<ReturnType<typeof captureHistory>>,
	): Promise<void> {
		try {
			if (historyFault) {
				return;
			}
			const { caret, sequence, ...edit } = capture;
			contentCapture?.transition('recording');
			const revision = await recordProjectHistory({ ...edit, baseCommit: historyCurrent }, caret);
			historyCurrent = revision.commit;
			if (sequence !== undefined) {
				contentCapture?.confirm(sequence, revision.commit, edit.chapters);
			}
			if (historyOpen && !historyRevisions.some(({ commit }) => commit === revision.commit)) {
				historyRevisions = [...historyRevisions, revision];
			}
		} catch (error) {
			blockHistory('Could not confirm recording the revision', error);
		} finally {
			recording--;
		}
	}

	function flushHistory(): void {
		if (
			!base ||
			composing ||
			operation === 'close' ||
			operation === 'check' ||
			historyTransitions ||
			historyFault ||
			blocked ||
			uncertain ||
			closePrompt
		) {
			return;
		}
		const capture = captureHistory();
		if (capture) {
			void inProjectOrder(() => writeHistory(capture));
		}
	}

	async function recordBeforeHistoryTransition(): Promise<boolean> {
		if (!base || composing || historyFault || blocked || uncertain || closePrompt) {
			return false;
		}
		return recordPendingHistory();
	}

	async function recordPendingHistory(): Promise<boolean> {
		const capture = captureHistory();
		if (capture) {
			await writeHistory(capture);
		}
		return !historyFault;
	}

	function jumpToManuscriptBoundary(edge: 'start' | 'end'): void {
		const index = edge === 'start' ? 0 : -1;
		const target = chapters.at(index);
		if (!gitUndoTrial || !target || historyControlsLocked || navigationLocked) {
			return;
		}
		if (pagedEditor?.loadedChapterIds().at(index) === target.id) {
			pagedEditor.navigateToBoundary(edge);
		} else {
			void jumpInHistoryWorkspace(target.id, edge);
		}
	}

	async function jumpInHistoryWorkspace(id: string, destination?: 'start' | 'end'): Promise<void> {
		if (navigationLocked || uncertain || blocked || !liveIds.has(id)) {
			return;
		}
		contentCapture?.interrupt();
		historyTransitions++;
		chapterError = '';
		try {
			await inProjectOrder(async () => {
				if (!(await recordBeforeHistoryTransition())) {
					return;
				}
				if (!drafts.has(id)) {
					const document = await readChapter(id);
					const doc = decodeChapter(document);
					putDraft(id, { doc, saved: doc });
				}
				showHistoryChapter(id);
				if (destination) {
					await tick();
					pagedEditor?.navigateToBoundary(destination, true);
				}
			});
		} catch (error) {
			problem = `Could not load this chapter: ${errorText(error)}`;
		} finally {
			historyTransitions--;
			scheduleHistoryRecord();
		}
	}

	function showHistoryChapter(id: string): void {
		readGeneration++;
		pagedViewVersion++;
		selectedId = id;
		pagedOpeningChapter = undefined;
		pagedCurrentId = undefined;
		outlinePosition = undefined;
		chapterError = '';
	}

	async function applyHistoryVisit(
		visit: HistoryVisit,
		mounted: readonly string[],
		fallbackChapter?: string,
	): Promise<string | undefined> {
		const outline = visit.current.chapters;
		const ids = outline.map(({ id }) => id);
		const changed = new Set(visit.changed);
		const updated = new Map(drafts);
		for (const id of changed) {
			const document = visit.bodies[id];
			if (document === undefined) {
				if (mounted.includes(id) && ids.includes(id)) {
					throw new Error('The revision did not include a changed open chapter.');
				}
				updated.delete(id);
			} else {
				const doc = decodeChapter(document);
				updated.set(id, { doc, saved: doc });
			}
		}
		const start = ids.indexOf(mounted[0]);
		const keepView =
			mounted.length > 0 &&
			start >= 0 &&
			mounted.every((id, index) => !changed.has(id) && ids[start + index] === id);
		const preferred = pagedCurrentId ?? selectedId;
		const target =
			preferred && ids.includes(preferred)
				? preferred
				: fallbackChapter && ids.includes(fallbackChapter)
					? fallbackChapter
					: ids[0];
		if (!keepView && target && !updated.has(target)) {
			const document = await readChapter(target);
			const doc = decodeChapter(document);
			updated.set(target, { doc, saved: doc });
		}
		drafts = updated;
		chapters = outline;
		capturedOutline = outline;
		historyCurrent = visit.current.commit;
		contentCapture?.visit(visit.current);
		if (!keepView && target) {
			showHistoryChapter(target);
			return target;
		}
	}

	async function navigateHistory(
		direction: HistoryDirection,
		restoreEditor = false,
	): Promise<void> {
		if (
			!gitUndoTrial ||
			!base ||
			previewCommit ||
			composing ||
			closePrompt ||
			renamingChapter ||
			historyFault ||
			blocked ||
			uncertain ||
			operation === 'close'
		) {
			return;
		}
		const editorFocused = () =>
			document.activeElement?.getAttribute('aria-label') === 'Paged chapter';
		const requestedFromEditor = editorFocused();
		contentCapture?.interrupt();
		historyTransitions++;
		try {
			await inProjectOrder(async () => {
				try {
					if (!(await recordBeforeHistoryTransition())) {
						return;
					}
					const restore = restoreEditor || requestedFromEditor || editorFocused();
					const mounted = pagedEditor?.loadedChapterIds() ?? [];
					const savedSelection = restore ? pagedEditor?.captureRevisionSelection() : undefined;
					const loaded = [...drafts.keys()];
					const fromCommit = historyCurrent;
					contentCapture?.transition('moving');
					const visit = await moveProjectHistory(fromCommit, direction, loaded);
					if (!visit) {
						contentCapture?.transition('unchanged');
						return;
					}
					const to = direction.kind === 'undo' ? visit.caret?.before : visit.caret?.after;
					const remounted = await applyHistoryVisit(visit, mounted, to?.chapter);
					if (!remounted || !restore) {
						return;
					}
					// The next queued move must capture from the restored view, not its initial selection.
					await tick();
					const from = direction.kind === 'undo' ? visit.caret?.after : visit.caret?.before;
					if (!pagedEditor?.restoreRevisionSelection(savedSelection, from, to)) {
						pagedEditor?.navigateChapter(remounted);
					}
				} catch (error) {
					blockHistory('Could not confirm the revision change', error);
				}
			});
		} finally {
			historyTransitions--;
			scheduleHistoryRecord();
		}
		if (historyOpen && !historyRevisions.some(({ commit }) => commit === historyCurrent)) {
			void refreshHistoryList();
		}
	}

	function closeRevisionPreview(): void {
		previewGeneration++;
		previewCommit = undefined;
		revisionPreview = undefined;
		revisionPreviewDoc = undefined;
		revisionPreviewPending = false;
		revisionPreviewError = '';
	}

	async function loadRevisionPreview(commit: string, chapter?: string): Promise<void> {
		const generation = ++previewGeneration;
		revisionPreviewPending = true;
		revisionPreviewError = '';
		try {
			const preview = await inProjectOrder(async () => {
				if (!base || generation !== previewGeneration) {
					return;
				}
				return previewProjectHistory(commit, chapter);
			});
			if (preview && generation === previewGeneration) {
				const doc = preview.document === null ? undefined : decodeChapter(preview.document);
				revisionPreviewDoc = doc;
				revisionPreview = preview;
			}
		} catch (error) {
			if (generation === previewGeneration) {
				revisionPreviewError = `Could not preview the revision: ${errorText(error)}`;
			}
		} finally {
			if (generation === previewGeneration) {
				revisionPreviewPending = false;
			}
		}
	}

	function openRevisionPreview(commit: string): void {
		if (!base || historyControlsLocked) {
			return;
		}
		previewCommit = commit;
		void loadRevisionPreview(commit, pagedCurrentId ?? selectedId);
	}

	async function refreshHistoryList(): Promise<void> {
		if (historyListPending || !base || !historyOpen || historyFault || operation === 'close') {
			return;
		}
		historyListPending = true;
		historyListError = '';
		try {
			await inProjectOrder(async () => {
				historyRevisions = await readProjectHistory();
			});
		} catch (error) {
			historyListError = `Could not load revision history: ${errorText(error)}`;
		} finally {
			historyListPending = false;
		}
	}

	function showHistoryList(open: boolean): void {
		historyOpen = open;
		if (open) {
			void refreshHistoryList();
		}
	}

	function settlePagedComposition(active: boolean, teardown = false): void {
		composing = active;
		if (!active) {
			if (teardown) {
				contentCapture?.stop();
			} else {
				acceptContent();
			}
			scheduleHistoryRecord();
		}
	}

	function useFileUpdateInterval(seconds: number | null): void {
		fileUpdateInterval = seconds;
		automaticFileUpdates = seconds !== null;
		fileUpdateSeconds = seconds ?? DEFAULT_FILE_UPDATE_SECONDS;
		automaticUpdatesPaused = false;
		fileUpdateSettingsError = '';
	}

	async function loadFileUpdateSettings(): Promise<void> {
		try {
			const seconds = await inProjectOrder(readFileUpdateInterval);
			useFileUpdateInterval(seconds);
		} catch (error) {
			useFileUpdateInterval(null);
			fileUpdateSettingsError = `Could not load automatic file update settings: ${errorText(error)}`;
		}
	}

	async function applyFileUpdateSettings(event: SubmitEvent): Promise<void> {
		event.preventDefault();
		if (fileUpdateSettingsDisabled) {
			return;
		}
		const seconds = automaticFileUpdates ? fileUpdateSeconds : null;
		if (
			seconds !== null &&
			(seconds === undefined ||
				!Number.isInteger(seconds) ||
				seconds < 1 ||
				seconds > MAX_FILE_UPDATE_SECONDS)
		) {
			fileUpdateSettingsError = `Enter a whole number from 1 to ${MAX_FILE_UPDATE_SECONDS}.`;
			return;
		}
		operation = 'file-update-settings';
		try {
			await inProjectOrder(() => setFileUpdateInterval(seconds));
			useFileUpdateInterval(seconds);
		} catch (error) {
			fileUpdateSettingsError = `Could not change automatic file update settings: ${errorText(error)}`;
		} finally {
			operation = undefined;
		}
	}

	function setPluginFileUpdateGrant(panel: FileUpdatePanel, allowed: boolean): void {
		if (!base || !gitUndoTrial || panel !== pluginFileUpdatePanel || operation === 'close') {
			return;
		}
		if (!allowed) {
			pluginFileUpdateGrant = undefined;
			return;
		}
		const grant: FileUpdateGrant = {
			panel,
			requestUpdate() {
				if (pluginFileUpdateGrant === grant && pluginFileUpdatePanel === panel) {
					requestBackgroundFileUpdate();
				}
			},
		};
		pluginFileUpdateGrant = grant;
	}

	$effect(() => {
		const grant = pluginFileUpdateGrant;
		if (grant && grant.panel !== pluginFileUpdatePanel) {
			pluginFileUpdateGrant = undefined;
		}
	});

	function requestBackgroundFileUpdate(): void {
		// Let the normal recorder finish the typing burst before publishing its revision.
		if (canSave && !historyPending && !automaticUpdatesPaused) {
			void updateProjectFiles();
		}
	}

	$effect(() => {
		const seconds = fileUpdateInterval;
		if (seconds === null || automaticUpdatesPaused) {
			return;
		}
		const timer = window.setInterval(requestBackgroundFileUpdate, seconds * 1_000);
		return () => window.clearInterval(timer);
	});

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
		uncertainHistoryCommit = undefined;
		clearFeedback();

		const filesCurrent = receipt.visibleFilesCurrent && receipt.indexCurrent;
		if (gitUndoTrial) {
			automaticUpdatesPaused = !filesCurrent;
			if (desktopProject && filesCurrent) {
				ToastManager.addToast('Project files updated.');
			}
		}
		if (!filesCurrent) {
			const stale =
				!receipt.visibleFilesCurrent && !receipt.indexCurrent
					? 'the visible chapter files and the Git staging index are out of date'
					: !receipt.visibleFilesCurrent
						? 'the visible chapter files are out of date'
						: 'the Git staging index is out of date';
			blocked = gitUndoTrial
				? `The revision is recorded, but ${stale}. Further file updates are blocked.`
				: `The save committed, but ${stale}. Further saves are blocked.`;
		}
	}

	async function save(): Promise<void> {
		if (!base || !canSave) {
			return;
		}
		if (gitUndoTrial) {
			await updateProjectFiles();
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

	async function updateProjectFiles(): Promise<void> {
		if (!base) {
			return;
		}
		contentCapture?.interrupt();
		flushHistory();
		const capture: SaveCapture = {
			attempt: crypto.randomUUID(),
			baseCommit: base.commit,
			chapters,
			bodies: new Map(),
			retiredChapterIds: [],
		};
		operation = 'save';
		clearFeedback();
		try {
			await inProjectOrder(async () => {
				if (historyFault || capture.baseCommit === historyCurrent) {
					return;
				}
				uncertainHistoryCommit = historyCurrent;
				const receipt = await saveProjectHistory(capture, historyCurrent);
				confirmSaveReceipt(capture, receipt);
			});
		} catch (error) {
			uncertain = capture;
			automaticUpdatesPaused = true;
			problem = `Could not confirm the project file update: ${errorText(error)} Recorded revisions are still in history.`;
		} finally {
			operation = undefined;
			scheduleHistoryRecord();
		}
	}

	function confirmSaveReceipt(capture: SaveCapture, receipt: SaveReceipt): void {
		if (gitUndoTrial && receipt.commit !== uncertainHistoryCommit) {
			throw new Error(
				'The receipt does not match the revision selected for the project file update.',
			);
		}
		recordReceipt(capture, receipt);
	}

	function historyShortcut(event: KeyboardEvent): void {
		if (
			!gitUndoTrial ||
			!base ||
			event.defaultPrevented ||
			event.isComposing ||
			event.altKey ||
			event.metaKey === event.ctrlKey ||
			event.target instanceof HTMLInputElement ||
			event.target instanceof HTMLTextAreaElement
		) {
			return;
		}
		const key = event.key.toLowerCase();
		if (key !== 'z' && (key !== 'y' || event.shiftKey)) {
			return;
		}
		event.preventDefault();
		if (!event.repeat) {
			void navigateHistory({ kind: key === 'y' || event.shiftKey ? 'redo' : 'undo' });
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
		if (writer || nativeFileMenu) {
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
			const receipt = gitUndoTrial
				? await inProjectOrder(() => checkProjectSave(capture))
				: await checkProjectSave(capture);
			if (receipt === null) {
				uncertain = undefined;
				uncertainHistoryCommit = undefined;
				notice = gitUndoTrial
					? 'The project files were not updated. You can try again.'
					: 'The save did not commit. You can try Save again.';
			} else {
				confirmSaveReceipt(capture, receipt);
			}
		} catch (error) {
			clearFeedback();
			problem = gitUndoTrial
				? `Could not check the project file update: ${errorText(error)} Recorded revisions are still in history.`
				: `Could not check Save: ${errorText(error)} Your working draft is still open.`;
		} finally {
			operation = undefined;
			scheduleHistoryRecord();
		}
	}

	function closeFromFile(): void {
		if (canClose) {
			requestClose('project');
		}
	}

	function requestClose(action: CloseAction): void {
		if (manuscriptReading || ((incremental || gitUndoTrial) && composing) || historyTransitions) {
			notice = manuscriptReading
				? 'Wait for the chapter read to finish before closing.'
				: historyTransitions
					? 'Wait for the revision change before closing.'
					: 'Finish entering text before closing.';
			return;
		}
		if (operation) {
			if (operation === 'save' || operation === 'check') {
				notice = gitUndoTrial
					? 'Wait for the project file update or check to finish before closing.'
					: 'Wait for Save or Check Save to finish before closing.';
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
		if (gitUndoTrial) {
			if (historyFault) {
				closePrompt = action;
				return;
			}
			if (renamingChapter) {
				notice = 'Finish or cancel the chapter rename before closing.';
				return;
			}
		} else if (dirty || uncertain || navigationLocked) {
			closePrompt = action;
			return;
		}
		void performClose(action);
	}

	function dismissClosePrompt(): void {
		closeDialog?.close();
		closePrompt = undefined;
		scheduleHistoryRecord();
	}

	async function performClose(action: CloseAction, discard = false): Promise<void> {
		if (!base || operation || manuscriptReading || ((incremental || gitUndoTrial) && composing)) {
			return;
		}
		operation = 'close';
		contentCapture?.transition('closing');
		contentCapture?.interrupt();
		dismissClosePrompt();
		clearFeedback();
		try {
			if (gitUndoTrial) {
				stopRecordingTimer();
				const closed = await inProjectOrder(async () => {
					// A file update can be unconfirmed even when the history revision is known.
					if (!discard && (historyFault || !(await recordPendingHistory()))) {
						return false;
					}
					await closeProject();
					return true;
				});
				if (!closed) {
					return;
				}
			} else {
				await closeProject();
			}
			contentCapture?.stop();
			contentCapture = undefined;
			readGeneration++;
			base = undefined;
			chapters = [];
			drafts = new Map();
			selectedId = undefined;
			pagedOpeningChapter = undefined;
			pagedCurrentId = undefined;
			outlinePosition = undefined;
			chapterError = '';
			uncertain = undefined;
			uncertainHistoryCommit = undefined;
			historyFault = '';
			historyCurrent = '';
			useFileUpdateInterval(null);
			pluginFileUpdateGrant = undefined;
			pendingHistoryCaret = undefined;
			closeRevisionPreview();
			capturedOutline = [];
			historyOpen = false;
			historyRevisions = [];
			historyListError = '';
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
			scheduleHistoryRecord();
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
		const disconnectRevisions = revisionHistorySlot?.connect(() =>
			base && gitUndoTrial
				? {
						current: historyCurrent,
						published: base.commit,
						revisions: historyRevisions,
						locked: historyControlsLocked,
						error: historyListError,
						onToggle: showHistoryList,
						onRefresh: refreshHistoryList,
						onVisit: (commit) => void navigateHistory({ kind: 'visit', commit }),
						onPreview: openRevisionPreview,
					}
				: undefined,
		);
		const disconnectOutline = outlineSlot.connect(() => ({
			projectLoaded: !!base,
			projectTitle: desktopProject ? base?.title : undefined,
			position: visiblePosition,
			projectMenu: outlineMenu,
			chapters,
			currentId: incremental
				? manuscriptCurrentId
				: (visiblePosition?.chapterId ?? pagedCurrentChapter?.id ?? selectedId),
			locked: !base || !!manuscript || (incremental ? incrementalNavigationLocked : outlineLocked),
			organize: !!base && !manuscript && (!pagedNeighborTrial || gitUndoTrial),
			canDrag: !!incremental,
			canExtendSelection: !!incremental,
			organizationLocked: incremental
				? incrementalOrganizationLocked
				: gitUndoTrial && historyControlsLocked,
			renaming: renamingChapter,
			onAction: onOutlineAction,
		}));
		let stopped = false;
		let unlisten: (() => void) | undefined;
		if (writer) {
			void pickProject('open');
		} else {
			if (Reflect.get(window, '__writersIdeNativeProjectFileMenu') === true) {
				nativeFileMenu = attachNativeFileMenu(handleFileAction, finishNativeMenuStartup);
			} else {
				showFileToolbar();
			}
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
		}
		return () => {
			stopped = true;
			contentCapture?.stop();
			pluginFileUpdateGrant = undefined;
			stopRecordingTimer();
			disconnectOutline();
			disconnectRevisions?.();

			unlisten?.();
			nativeFileMenu?.dispose();
			fileToolbar?.dispose();
		};
	});
</script>

<svelte:window onkeydowncapture={historyShortcut} onkeydown={fileShortcut} />

{#if previewCommit}
	{@const commit = previewCommit}
	<HistoryPreviewDialog
		{commit}
		preview={revisionPreview}
		doc={revisionPreviewDoc}
		pending={revisionPreviewPending}
		error={revisionPreviewError}
		onChapter={(id) => loadRevisionPreview(commit, id)}
		onClose={closeRevisionPreview}
	/>
{/if}

{#snippet restoreFile()}
	{#if fileToolbar && !fileToolbar.visible}
		<button type="button" onclick={fileToolbar.restore}>Restore File Toolbar</button>
	{/if}
{/snippet}

{#snippet generalSettings()}
	{#if base && gitUndoTrial}
		<section aria-label="Current Project">
			<h2>Current Project: {base.title}</h2>
			<h3>Automatic Project File Updates</h3>
			<p>
				Updates the ordinary files for other tools. Your edits are recorded in history either way.
			</p>
			<form onsubmit={applyFileUpdateSettings}>
				<label>
					<input
						type="checkbox"
						bind:checked={automaticFileUpdates}
						disabled={fileUpdateSettingsDisabled}
					/>
					Update files automatically
				</label>
				<label>
					Interval in seconds
					<input
						type="number"
						min="1"
						max={MAX_FILE_UPDATE_SECONDS}
						step="1"
						bind:value={fileUpdateSeconds}
						required={automaticFileUpdates}
						disabled={fileUpdateSettingsDisabled || !automaticFileUpdates}
					/>
				</label>
				<button type="submit" disabled={fileUpdateSettingsDisabled}
					>Apply File Update Settings</button
				>
			</form>
			<p role="status">
				{#if fileUpdateInterval === null}Automatic file updates are off.
				{:else if automaticUpdatesPaused}Automatic file updates are paused. Update the files
					manually to resume.
				{:else}Automatic file updates check every {fileUpdateInterval} seconds.
				{/if}
			</p>
			{#if fileUpdateSettingsError}<p role="alert">{fileUpdateSettingsError}</p>{/if}
		</section>
	{:else if !base}
		<p>Open a project to see its settings.</p>
	{:else}
		<p>This project has no automatic file update settings.</p>
	{/if}
{/snippet}

{#snippet pluginSettings()}
	{#if base && gitUndoTrial}
		{#if pluginFileUpdatePanel}
			{@const panel = pluginFileUpdatePanel}
			<section aria-label="Project File Update Scheduler">
				<h2>Project File Update Scheduler</h2>
				<label>
					<input
						type="checkbox"
						checked={pluginFileUpdateGrant?.panel === panel}
						onchange={(event) => setPluginFileUpdateGrant(panel, event.currentTarget.checked)}
					/>
					Allow this plugin to update this project's files
				</label>
				{#if pluginFileUpdateGrant?.panel === panel}
					<p>The plugin requests file updates periodically while the project is open.</p>
					<button type="button" onclick={pluginFileUpdateGrant.requestUpdate}
						>Request File Update Now</button
					>
				{/if}
			</section>
		{/if}
	{/if}
{/snippet}

{#if base && pluginFileUpdateGrant && pluginFileUpdateGrant.panel === pluginFileUpdatePanel}
	{@const grant = pluginFileUpdateGrant}
	<grant.panel.component requestUpdate={grant.requestUpdate} />
{/if}

<section
	class="workspace"
	aria-label="Local project workspace"
	inert={operation === 'close'}
	{@attach () => {
		const slot = settingsSlot;
		return untrack(() => slot?.connect({ general: generalSettings, plugins: pluginSettings }));
	}}
>
	<div class="project-main">
		{#if base && !desktopProject}
			<header aria-label="Open project">
				<h1>{base.title}</h1>
				<p role="status">
					{#if operation === 'save'}{gitUndoTrial ? 'Updating project files…' : 'Saving…'}
					{:else if operation === 'check'}{gitUndoTrial
							? 'Checking file update…'
							: 'Checking Save…'}
					{:else if uncertain}{gitUndoTrial
							? 'The last project file update is unconfirmed.'
							: 'The last save is unconfirmed.'}
					{:else if gitUndoTrial && blocked}Project files need attention.
					{:else if gitUndoTrial && historyFault}Some edits could not be confirmed in history.
					{:else if gitUndoTrial && historyPending}Recording edits…
					{:else if gitUndoTrial && dirty}Project files are out of date.
					{:else if gitUndoTrial}Project files are current.
					{:else if dirty}There are unsaved edits.
					{:else}There are no unsaved edits.
					{/if}
				</p>
				{#if gitUndoTrial}
					<button
						type="button"
						disabled={historyStepLocked}
						onclick={() => navigateHistory({ kind: 'undo' }, true)}>Undo Revision</button
					>
					<button
						type="button"
						disabled={historyStepLocked}
						onclick={() => navigateHistory({ kind: 'redo' }, true)}>Redo Revision</button
					>
				{/if}
				{#if writer}
					<button type="button" disabled={!canClose} onclick={closeFromFile}>Close Project</button>
				{:else}
					{@render restoreFile()}
				{/if}
			</header>
		{/if}
		<div class="workspace-content" class:main-surface={!!incremental || pagedChapterTrial || !base}>
			{#if base && desktopProject}
				{@render restoreFile()}
				{#if operation === 'save'}
					<p role="status">Updating project files…</p>
				{:else if operation === 'check'}
					<p role="status">Checking file update…</p>
				{/if}
			{/if}
			{#if !base}
				<div class="empty-state">
					<h1>No project open</h1>
					{#if writer}
						<p role="status">{operation ? 'Opening fixture…' : 'Fixture closed'}</p>
					{:else if namingProject}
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
						>{gitUndoTrial ? 'Check File Update' : 'Check Save'}</button
					>
				{/if}
				{#if manuscriptMergeTrial && !pagedChapterTrial && !manuscript && !incremental}
					<button type="button" onclick={openManuscript} disabled={!canEnterManuscript}
						>Open Manuscript Merge Trial</button
					>
				{/if}
				{#if blocked}<p role="alert">{blocked}</p>{/if}
				{#if historyFault}<p role="alert">{historyFault}</p>{/if}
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
						{#if !desktopProject}<h2>{(pagedCurrentChapter ?? selectedChapter).title}</h2>{/if}
						{#if selectedDraft && pagedChapterTrial}
							{#key `${id}:${pagedViewVersion}`}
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
									onComposition={settlePagedComposition}
									gitHistory={gitUndoTrial}
									boundedPages={boundedPageTrial}
									hideTrialLabel={desktopProject}
									onOutlinePosition={desktopProject ? showOutlinePosition : undefined}
									{historyNavigationLocked}
									onHistoryBoundary={flushHistory}
									onHistoryEdit={gitUndoTrial ? noteHistoryEdit : undefined}
									onAuthoredUpdate={acceptContent}
									onHistoryShortcut={(kind) => navigateHistory({ kind })}
									onManuscriptBoundary={gitUndoTrial ? jumpToManuscriptBoundary : undefined}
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
			aria-label={gitUndoTrial ? 'Unconfirmed history' : 'Unsaved edits'}
			oncancel={(event) => {
				event.preventDefault();
				dismissClosePrompt();
			}}
		>
			{#if gitUndoTrial}
				<h2>Close after a history error?</h2>
				<p>
					Some changes could not be confirmed in history. Stay open to copy any text you need.
					Closing can lose changes that were not recorded.
				</p>
			{:else}
				<h2>Close with unsaved edits?</h2>
				<p>Stay open to keep working. Discarding edits cannot be undone.</p>
				{#if uncertain}<p>The last save is unconfirmed. Stay open to check it.</p>{/if}
			{/if}
			<div class="actions">
				<button type="button" onclick={dismissClosePrompt}>Stay Open</button>
				<button type="button" onclick={() => performClose(action, true)}
					>{gitUndoTrial ? 'Close Anyway' : 'Discard Unsaved Edits'}</button
				>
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
