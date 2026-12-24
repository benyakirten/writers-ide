import { TextSelection } from 'prosemirror-state';
import type { EditorView } from 'prosemirror-view';
import { decodeMarkedContent } from '../../../e2e/fixtures/word-processing/layout-marker-model';
import { incrementalNative } from './incremental-protocol';
import { IncrementalSession } from './incremental-session';

const chapterId = 'chapter';
const noteId = 'research-1';
const chapterSixId = 'chapter-6';
const saveOptions = { pause: false, fail: false };

function check(ok: unknown, message: string): asserts ok {
	if (!ok) {
		throw new Error(message);
	}
}

async function waitFor(test: () => boolean | Promise<boolean>, message: string): Promise<void> {
	const deadline = performance.now() + 5000;
	while (!(await test())) {
		check(performance.now() < deadline, message);
		await new Promise((resolve) => window.setTimeout(resolve, 25));
	}
}

function button(id: string): HTMLButtonElement {
	const element = document.getElementById(id);
	check(element instanceof HTMLButtonElement, `Missing control: ${id}`);
	return element;
}

function click(id: string): void {
	const control = button(id);
	check(!control.disabled, `Unavailable control: ${id}`);
	control.click();
}

function selectOption(id: string): void {
	const input = document.getElementById(id);
	check(input instanceof HTMLInputElement, `Missing control: ${id}`);
	input.checked = true;
	input.dispatchEvent(new Event('change', { bubbles: true }));
}

function enterFixtureText(view: EditorView): void {
	const start = TextSelection.atStart(view.state.doc).from;
	const selection = TextSelection.create(view.state.doc, start, start + 1);
	view.dispatch(view.state.tr.setSelection(selection));
	view.focus();
	// Exercise the WebView's editor input handler without touching the system clipboard.
	const clipboardData = new DataTransfer();
	clipboardData.setData('text/plain', 'Z');
	const paste = new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true });
	view.dom.dispatchEvent(paste);
}

async function readActive() {
	const catalog = await incrementalNative.catalog();
	const chapter = await incrementalNative.body(catalog.point, chapterId);
	const note = await incrementalNative.body(catalog.point, noteId);
	const doc = decodeMarkedContent(chapter.text);
	const chapterSix = catalog.items.find((item) => item.id === chapterSixId);
	check(chapterSix, 'Missing Chapter Six in the saved catalog.');
	return { catalog, chapter, doc, note, chapterSix };
}

type Disk = Awaited<ReturnType<typeof readActive>>;

function checkSameContents(actual: Disk, expected: Disk, label: string): void {
	check(actual.chapter.text === expected.chapter.text, `${label}: different Chapter Five.`);
	check(actual.note.text === expected.note.text, `${label}: different note.`);
	check(
		actual.chapterSix.parentId === expected.chapterSix.parentId,
		`${label}: different Chapter Six parent.`,
	);
	check(
		actual.chapterSix.position === expected.chapterSix.position,
		`${label}: different Chapter Six position.`,
	);
	check(
		actual.chapterSix.bodyVersion === expected.chapterSix.bodyVersion,
		`${label}: different Chapter Six body version.`,
	);
}

async function delayedSave(session: IncrementalSession, view: EditorView, seed: Disk) {
	const initialRevision = session.workingRevision;
	click('incremental-group');
	const captured = session.current;
	const capturedRevision = session.workingRevision;
	check(
		capturedRevision === initialRevision + 1 &&
			!captured.doc.eq(seed.doc) &&
			captured.note !== undefined &&
			captured.note !== seed.note.text &&
			captured.parentId === 'book-b' &&
			session.canUndo,
		'The grouped action did not stage all three changes in a single revision.',
	);
	selectOption('incremental-pause');
	await waitFor(() => !button('incremental-save').disabled, 'Save did not enable.');
	click('incremental-save');
	await waitFor(
		async () => (await incrementalNative.status()).paused,
		'Native write did not pause.',
	);

	enterFixtureText(view);
	const draft = session.current.doc;
	const draftRevision = session.workingRevision;
	const editorState = view.state;
	check(
		draftRevision === capturedRevision + 1 &&
			draft.textContent.startsWith('Z') &&
			view.state.doc === draft,
		'Controlled WebView input did not update the live authored chapter during the pause.',
	);
	check(document.activeElement === view.dom, 'The editor did not receive focus.');

	const during = await readActive();
	check(
		during.catalog.revision === seed.catalog.revision &&
			during.catalog.point === seed.catalog.point,
		'Paused save changed the disk head before commit.',
	);
	checkSameContents(during, seed, 'Paused save');
	await incrementalNative.release();
	await waitFor(() => !session.busy, 'Released save did not finish.');

	check(
		session.storedWorkingRevision === capturedRevision &&
			session.workingRevision === draftRevision &&
			session.current.doc === draft &&
			session.current.note === captured.note &&
			session.current.parentId === captured.parentId,
		'The receipt lost the live draft or claimed it saved the newer edit.',
	);
	check(
		view.state === editorState && document.activeElement === view.dom,
		'The receipt changed the editor state, selection or focus.',
	);
	const receipt = session.lastSave;
	check(
		receipt?.bodyWrites === 2 && receipt.placementWrites === 1,
		'Grouped save wrote unexpected rows.',
	);
	const saved = await readActive();
	check(
		saved.catalog.point === 3 &&
			saved.catalog.parent === seed.catalog.point &&
			saved.doc.eq(captured.doc) &&
			saved.note.text === captured.note &&
			saved.chapterSix.parentId === captured.parentId &&
			saved.chapterSix.bodyVersion === seed.chapterSix.bodyVersion,
		'Disk did not contain exactly the captured group.',
	);
	return { receipt, saved };
}

async function checkFailedFollowUp(session: IncrementalSession, saved: Disk): Promise<void> {
	const { doc } = session.current;
	const revision = session.workingRevision;
	selectOption('incremental-fail');
	click('incremental-save');
	await waitFor(
		() =>
			!session.busy &&
			Boolean(
				document.getElementById('incremental-save-status')?.textContent?.startsWith('Save failed:'),
			),
		'Explicit failing follow-up did not settle.',
	);
	check(
		session.current.doc === doc &&
			session.workingRevision === revision &&
			session.storedWorkingRevision < revision,
		'Failed save did not leave the later draft pending.',
	);
	const after = await readActive();
	check(
		after.catalog.point === saved.catalog.point &&
			after.catalog.revision === saved.catalog.revision,
		'Failed follow-up advanced the disk head.',
	);
	checkSameContents(after, saved, 'Failed follow-up');
}

async function undoFromFreshOpen(seed: Disk, saved: Disk) {
	const bodyReads: string[] = [];
	let saveCalls = 0;
	const port = {
		...incrementalNative,
		body(point: number, itemId: string) {
			bodyReads.push(itemId);
			return incrementalNative.body(point, itemId);
		},
		save(...args: Parameters<typeof incrementalNative.save>) {
			saveCalls += 1;
			return incrementalNative.save(...args);
		},
	};
	const fresh = await IncrementalSession.open(port, () => {});
	const opened = fresh.current;
	const openedRevision = fresh.workingRevision;
	check(
		fresh.startup.readBodies === 1 &&
			bodyReads.join(',') === chapterId &&
			opened.doc.eq(saved.doc) &&
			opened.point === saved.catalog.point &&
			opened.parentId === saved.chapterSix.parentId &&
			opened.note === undefined,
		'Fresh session did not load just the saved Chapter Five and its catalog.',
	);
	const openedNote = await incrementalNative.body(opened.point, noteId);
	check(openedNote.text === saved.note.text, 'The reopened point resolved the wrong note.');

	check(await fresh.undo(), 'Fresh session could not Undo the group.');
	const undone = fresh.current;
	check(
		undone.point === seed.catalog.point &&
			undone.doc.eq(seed.doc) &&
			undone.parentId === seed.chapterSix.parentId &&
			undone.note === undefined &&
			fresh.workingRevision === openedRevision + 1 &&
			bodyReads.join(',') === `${chapterId},${chapterId}` &&
			saveCalls === 0,
		'One Undo did not restore the parent in memory with only a Chapter Five read.',
	);
	const restoredNote = await incrementalNative.body(undone.point, noteId);
	check(restoredNote.text === seed.note.text, 'Undo did not resolve the old note on demand.');
	const before = await readActive();
	check(
		before.catalog.point === saved.catalog.point &&
			before.catalog.revision === saved.catalog.revision,
		'Undo changed the committed head without Save.',
	);
	checkSameContents(before, saved, 'Working-only Undo');

	await fresh.save(saveOptions);
	const receipt = fresh.lastSave;
	check(
		receipt?.bodyWrites === 0 && receipt.placementWrites === 0,
		'Saving Undo rewrote content or placement.',
	);
	const after = await readActive();
	check(
		after.catalog.point === seed.catalog.point &&
			after.catalog.revision === saved.catalog.revision + 1,
		'Explicit Save did not commit the parent pointer.',
	);
	checkSameContents(after, seed, 'Saved Undo');
	const retained = await incrementalNative.body(saved.catalog.point, chapterId);
	const retainedNote = await incrementalNative.body(saved.catalog.point, noteId);
	const retainedCatalog = await incrementalNative.catalog(saved.catalog.point);
	const retainedSix = retainedCatalog.items.find((item) => item.id === chapterSixId);
	check(
		retained.text === saved.chapter.text &&
			retainedNote.text === saved.note.text &&
			retainedSix?.parentId === saved.chapterSix.parentId &&
			retainedSix?.position === saved.chapterSix.position,
		'Saving Undo did not retain the grouped point.',
	);
	return { freshStartup: fresh.startup, undoSave: receipt };
}

export async function runIncrementalSessionSmoke(
	session: IncrementalSession | undefined,
	view: EditorView | undefined,
	openStatus: string,
): Promise<void> {
	let error: string | null = null;
	let measurements: string | null = null;
	try {
		check(session && view, `Incremental editor did not open: ${openStatus}`);
		const seed = await readActive();
		const initial = session.current;
		const editorState = view.state;
		check(
			session.startup.readBodies === 1 &&
				initial.point === seed.catalog.point &&
				initial.doc.eq(seed.doc) &&
				initial.note === undefined,
			'Startup did not open only the active Chapter Five.',
		);
		const revision = session.workingRevision;
		const preview = await session.preview(1);
		const old = await incrementalNative.body(1, chapterId);
		check(
			preview.point === 1 &&
				preview.doc.eq(decodeMarkedContent(old.text)) &&
				!preview.doc.eq(initial.doc) &&
				preview.doc.textContent.includes('An earlier draft ends here'),
			'Preview did not read the exact older chapter.',
		);
		check(
			session.current.doc === initial.doc &&
				session.current.point === initial.point &&
				session.workingRevision === revision &&
				view.state === editorState,
			'Preview changed the live chapter, history point or editor state.',
		);

		const { receipt, saved } = await delayedSave(session, view, seed);
		await checkFailedFollowUp(session, saved);
		// Leave the unsaved text in the original editor. Reopen the captured group from disk.
		const undo = await undoFromFreshOpen(seed, saved);
		const retainedOld = await incrementalNative.body(1, chapterId);
		check(retainedOld.text === old.text, 'Saving and Undo changed the older preview source.');
		measurements = JSON.stringify({
			startup: session.startup,
			previewReadMs: preview.readMs,
			groupedSave: receipt,
			...undo,
		});
	} catch (cause) {
		error = String(cause);
	}
	await window.__TAURI__?.core.invoke('finish_smoke', { error, measurements });
}
