import { TextSelection } from 'prosemirror-state';
import type { EditorView } from 'prosemirror-view';
import chapter from '../../../e2e/fixtures/word-processing/authored-preview-chapter.json';
import {
	decodeMarkedContent,
	encodeMarkedContent,
} from '../../../e2e/fixtures/word-processing/layout-marker-model';
import { incrementalNative, type IncrementalRestartPhase } from './incremental-protocol';
import type { IncrementalSession } from './incremental-session';
import { invoke } from './protocol';

const reloadKey = 'incremental-writing-preview-reload';
const preview = '#writing-page-preview';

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

function click(id: string): void {
	const button = document.getElementById(id);
	check(button instanceof HTMLButtonElement && !button.disabled, `Unavailable control: ${id}`);
	button.click();
}

function previewPages(): number {
	return document.querySelectorAll(`${preview} .prosemirror-page`).length;
}

function previewHeading(): string | null | undefined {
	return document.querySelector(`${preview} .ProseMirror h2`)?.textContent;
}

function expected(prefix: string): string {
	const blocks = structuredClone(chapter.content);
	const heading = blocks[0]?.content?.[0];
	check(heading?.type === 'text' && 'text' in heading && heading.text, 'Missing fixture heading.');
	heading.text = prefix + heading.text;
	const doc = decodeMarkedContent(JSON.stringify(blocks));
	return encodeMarkedContent(doc);
}

function editHeading(view: EditorView, text: string): void {
	const start = TextSelection.atStart(view.state.doc);
	view.dispatch(view.state.tr.setSelection(start));
	view.focus();
	// Exercise WebView input without reading or changing the system clipboard.
	const clipboardData = new DataTransfer();
	clipboardData.setData('text/plain', text);
	view.dom.dispatchEvent(
		new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }),
	);
}

async function readDisk() {
	const catalog = await incrementalNative.catalog();
	const body = await incrementalNative.body(catalog.point, 'chapter');
	return { catalog, text: body.text };
}

async function saveAndReload(session: IncrementalSession, view: EditorView): Promise<void> {
	const seed = await readDisk();
	const initialRevision = session.workingRevision;
	const initialDoc = session.current.doc;
	const initialBytes = encodeMarkedContent(initialDoc);
	check(initialBytes === expected(''), 'The live seed does not match the authored sample.');
	check(
		document.querySelector(`${preview} .ProseMirror`)?.getAttribute('contenteditable') === 'false',
		'Preview is not read-only.',
	);
	const wide = previewPages();
	check(wide > 0, 'Wide preview did not mount.');
	click('writing-preview-narrow');
	await waitFor(() => previewPages() > wide, 'Narrowing did not add preview pages.');
	check(
		session.current.doc === initialDoc &&
			encodeMarkedContent(session.current.doc) === initialBytes &&
			session.workingRevision === initialRevision,
		'Reflow changed the clean working chapter.',
	);

	editHeading(view, 'A');
	await waitFor(() => previewHeading() === 'AHarbor approach', 'Preview did not reflect edit A.');
	const capturedRevision = session.workingRevision;
	check(
		capturedRevision === initialRevision + 1 &&
			encodeMarkedContent(session.current.doc) === expected('A'),
		'Edit A changed more than the heading.',
	);
	const pause = document.getElementById('incremental-pause');
	check(pause instanceof HTMLInputElement, 'Missing pause control.');
	pause.checked = true;
	pause.dispatchEvent(new Event('change', { bubbles: true }));
	await waitFor(
		() => !document.querySelector<HTMLButtonElement>('#incremental-save')?.disabled,
		'Save did not enable.',
	);
	click('incremental-save');
	await waitFor(
		async () => (await incrementalNative.status()).paused,
		'Native save did not pause.',
	);

	click('writing-preview-wide');
	await waitFor(() => previewPages() === wide, 'The preview did not widen during the pause.');
	check(
		session.workingRevision === capturedRevision,
		'Preview width advanced the edited revision.',
	);
	editHeading(view, 'B');
	await waitFor(() => previewHeading() === 'BAHarbor approach', 'Preview did not reflect edit B.');
	const editorState = view.state;
	check(
		encodeMarkedContent(session.current.doc) === expected('BA'),
		'Edit B changed more than the heading.',
	);
	const held = await readDisk();
	check(
		held.catalog.point === seed.catalog.point &&
			held.catalog.revision === seed.catalog.revision &&
			held.text === seed.text,
		'Paused write changed the stored chapter.',
	);
	await incrementalNative.release();
	await waitFor(() => !session.busy, 'Released write did not finish.');
	check(
		session.storedWorkingRevision === capturedRevision &&
			session.workingRevision === capturedRevision + 1,
		'Receipt covered the wrong working revision.',
	);
	check(
		view.state === editorState &&
			document.activeElement === view.dom &&
			previewHeading() === 'BAHarbor approach',
		'Receipt changed the live editor, focus, or preview.',
	);
	const a = await readDisk();
	check(
		a.catalog.parent === seed.catalog.point && a.text === expected('A'),
		'Disk did not contain exactly edit A.',
	);

	click('incremental-save');
	await waitFor(
		() => !session.busy && session.workingRevision === session.storedWorkingRevision,
		'Edit B did not commit.',
	);
	const b = await readDisk();
	check(
		b.catalog.parent === a.catalog.point && b.text === expected('BA'),
		'Disk did not contain exactly edit B.',
	);
	sessionStorage.setItem(reloadKey, 'true');
	click('incremental-reopen');
}

async function saveForProcessRestart(session: IncrementalSession, view: EditorView): Promise<void> {
	const seed = await readDisk();
	check(
		seed.catalog.point === 2 && encodeMarkedContent(session.current.doc) === expected(''),
		'First launch did not open the seed chapter.',
	);
	editHeading(view, 'A');
	await waitFor(
		() => previewHeading() === 'AHarbor approach',
		'The first edit did not reach the page preview.',
	);
	check(
		encodeMarkedContent(session.current.doc) === expected('A'),
		'The first edit changed more than the heading.',
	);
	click('incremental-save');
	await waitFor(
		() => !session.busy && session.storedWorkingRevision === session.workingRevision,
		'The first edit did not commit.',
	);
	const saved = await readDisk();
	check(
		saved.catalog.revision === seed.catalog.revision + 1 &&
			saved.catalog.parent === seed.catalog.point &&
			saved.text === expected('A'),
		'The first launch did not save the exact chapter as a child of the seed.',
	);
}

async function checkFreshEditor(
	session: IncrementalSession,
	prefix: string,
	parentPrefix: string,
): Promise<void> {
	const { storedPoint, storedRevision, parent } = session;
	const saved = expected(prefix);
	check(
		encodeMarkedContent(session.current.doc) === saved &&
			session.current.point === storedPoint &&
			parent !== null,
		'Reopen did not restore the saved chapter and point.',
	);
	const diskBefore = await readDisk();
	check(
		diskBefore.text === saved &&
			diskBefore.catalog.point === storedPoint &&
			diskBefore.catalog.revision === storedRevision &&
			diskBefore.catalog.parent === parent,
		'Reopen did not match the stored head.',
	);
	await waitFor(
		() => previewHeading() === `${prefix}Harbor approach`,
		'Reopen did not rebuild the page preview.',
	);
	check(
		document.querySelectorAll(`${preview} .prosemirror-page-end`).length === 1,
		'Reopen did not retain the explicit break.',
	);
	click('incremental-undo');
	await waitFor(
		() => previewHeading() === `${parentPrefix}Harbor approach`,
		'Undo did not rebuild the older preview.',
	);
	check(
		encodeMarkedContent(session.current.doc) === expected(parentPrefix) &&
			session.current.point === parent,
		'Undo did not restore the stored parent.',
	);
	const diskAfter = await readDisk();
	check(
		diskAfter.text === saved &&
			diskAfter.catalog.point === storedPoint &&
			diskAfter.catalog.revision === storedRevision,
		'Undo changed disk without Save.',
	);
}

export async function runIncrementalWritingPreviewSmoke(
	session: IncrementalSession | undefined,
	view: EditorView | undefined,
	openStatus: string,
	restartPhase?: IncrementalRestartPhase,
): Promise<void> {
	let error: string | null = null;
	try {
		check(session && view, `Writing editor did not open: ${openStatus}`);
		await waitFor(() => previewPages() > 0, 'Writing page preview did not open.');
		if (restartPhase === 'create') {
			await saveForProcessRestart(session, view);
		} else if (restartPhase === 'reopen') {
			await checkFreshEditor(session, 'A', '');
		} else {
			if (!sessionStorage.getItem(reloadKey)) {
				await saveAndReload(session, view);
				return;
			}
			sessionStorage.removeItem(reloadKey);
			await checkFreshEditor(session, 'BA', 'A');
		}
	} catch (cause) {
		error = String(cause);
	}
	await invoke('finish_smoke', { error });
}
