import { EditorState } from 'prosemirror-state';
import {
	samplePaste,
	sampleReplacementRange,
} from '../../../e2e/fixtures/word-processing/authored-save-source-sample';
import {
	decodeMarkedContent,
	encodeMarkedContent,
} from '../../../e2e/fixtures/word-processing/layout-marker-model';
import { ProjectSession } from './project-session';
import { appendShareParagraph } from './project-share-copy';
import { native } from './protocol';

type Opened = {
	revision: number;
	doc: string;
	secondChapter: string;
	notes: { id: string; text: string }[];
	undoDepth: number;
};
type Live = {
	revision: number;
	stored: number;
	authored: string;
	displayed: string;
	secondChapter: string;
	notes: { id: string; text: string }[];
	point: number;
	undo: number;
	redo: number;
	busy: boolean;
	pending: boolean;
	needsRetry: boolean;
	selection: { anchor: number; head: number };
	pages: number;
};

type RestartStage = { branchA: Live; branchB: Live; parent: Live };
const restartStageKey = 'project-session-smoke-restart';
const pasteRestartKey = 'project-session-paste-smoke-restart';

function requireCondition(ok: boolean, message: string): void {
	if (!ok) {
		throw new Error(message);
	}
}

function element<T extends HTMLElement = HTMLElement>(id: string): T {
	const found = document.getElementById(id);
	if (!found) {
		throw new Error(`Missing project session control: ${id}`);
	}
	return found as T;
}

function live(): Live | null {
	const text = element('project-summary').textContent;
	return text ? JSON.parse(text) : null;
}

async function waitFor(check: () => boolean | Promise<boolean>, message: string): Promise<void> {
	const deadline = performance.now() + 5000;
	while (!(await check())) {
		if (performance.now() >= deadline) {
			throw new Error(
				`${message} ${element('project-action-status').textContent} ${element('project-save-status').textContent}`,
			);
		}
		await new Promise((resolve) => window.setTimeout(resolve, 25));
	}
}

function snapshot(): Live {
	const state = live();
	if (!state) {
		throw new Error('Missing live project snapshot');
	}
	return state;
}

async function reopened(): Promise<Opened> {
	const output = element('project-reopened');
	const previous = output.textContent;
	element('project-reopen').click();
	await waitFor(() => output.textContent !== previous, 'Reopen did not return a new revision.');
	return JSON.parse(output.textContent ?? '');
}

function checkReopened(opened: Opened, expected: Live): void {
	requireCondition(opened.revision === expected.revision, 'Reopened the wrong revision.');
	requireCondition(opened.doc === expected.authored, 'Reopened different authored text.');
	requireCondition(
		opened.secondChapter === expected.secondChapter,
		'Reopened a different Chapter Six.',
	);
	checkNotes(opened.notes, expected.notes, 'Reopen');
	requireCondition(opened.undoDepth === expected.undo, 'Reopened the wrong Undo depth.');
}

function typeFixtureKey(key: string): void {
	element('project-keyboard').click();
	const editor = document.querySelector<HTMLElement>('.ProseMirror');
	if (!editor) {
		throw new Error('Chapter projection did not open.');
	}
	// A controlled keypress in the real WebView. The browser suite uses actual keyboard input.
	const event = new KeyboardEvent('keypress', { key, bubbles: true, cancelable: true });
	Object.defineProperty(event, 'charCode', { value: key.charCodeAt(0) });
	editor.dispatchEvent(event);
}

async function delayedSaveTrial(): Promise<Live> {
	const initial = snapshot();
	requireCondition(
		initial.pages > 1 &&
			initial.notes.length === 0 &&
			initial.secondChapter === 'Chapter Six begins on the far shore.',
		'Unexpected seed project.',
	);
	element('project-combine').click();
	await waitFor(
		() => snapshot().revision === initial.revision + 1,
		'Combined action did not advance the revision.',
	);
	const combined = snapshot();
	requireCondition(
		combined.undo === 1 && combined.revision === initial.revision + 1,
		'Combined action was not one revision and undo event.',
	);
	requireCondition(
		combined.authored.includes('#research-1') && combined.notes.length === 1,
		'Combined action lost the note or link.',
	);
	element('project-undo').click();
	await waitFor(
		() => snapshot().revision === combined.revision + 1,
		'Undo did not advance the revision.',
	);
	const undone = snapshot();
	requireCondition(
		undone.authored === initial.authored &&
			undone.notes.length === 0 &&
			undone.revision === combined.revision + 1,
		'Undo failed to restore both parts.',
	);
	element('project-redo').click();
	await waitFor(
		() => snapshot().revision === undone.revision + 1,
		'Redo did not advance the revision.',
	);
	const captured = snapshot();
	requireCondition(
		captured.authored === combined.authored &&
			captured.notes.length === 1 &&
			captured.revision === undone.revision + 1,
		'Redo failed to restore both parts.',
	);

	element<HTMLInputElement>('project-pause').checked = true;
	element('project-pause').dispatchEvent(new Event('change'));
	element('project-save').click();
	await waitFor(async () => (await native.status()).paused, 'Native writer did not pause.');
	typeFixtureKey('Z');
	await waitFor(
		() => snapshot().revision === captured.revision + 1,
		'Keyboard input was not accepted.',
	);
	const note = element<HTMLTextAreaElement>('project-note');
	note.value = 'Edited note during save.';
	note.dispatchEvent(new Event('input', { bubbles: true }));
	element('project-edit-note').click();
	await waitFor(
		() => snapshot().revision === captured.revision + 2,
		'Note edit did not advance the revision.',
	);
	const newer = snapshot();
	requireCondition(
		newer.revision === captured.revision + 2 && newer.authored.includes('Z'),
		'Missing live edit during pause.',
	);
	requireCondition(newer.notes[0]?.text === 'Edited note during save.', 'Missing live note edit.');
	checkReopened(await reopened(), initial);
	note.focus();
	const focus = document.activeElement;
	await native.release();
	await waitFor(() => !snapshot().busy, 'Paused save did not finish.');
	const after = snapshot();
	requireCondition(
		after.revision === newer.revision &&
			after.stored === captured.revision &&
			after.authored === newer.authored &&
			after.displayed === after.authored &&
			after.secondChapter === newer.secondChapter &&
			after.undo === newer.undo,
		'Receipt changed the live session or claimed it saved newer edits.',
	);
	requireCondition(
		after.selection.anchor === newer.selection.anchor &&
			after.selection.head === newer.selection.head,
		'Receipt reset the live selection.',
	);
	requireCondition(document.activeElement === focus, 'Receipt moved focus.');
	checkReopened(await reopened(), captured);
	element('project-save').click();
	await waitFor(
		() => !snapshot().busy && snapshot().stored === newer.revision,
		'Latest revision did not commit.',
	);
	checkReopened(await reopened(), newer);
	return newer;
}

async function commitForkAndRestart(branchA: Live): Promise<void> {
	element('project-history-0').click();
	await waitFor(() => snapshot().point === 0, 'Could not return to the fork parent.');
	const parent = snapshot();
	requireCondition(parent.notes.length === 0, 'The fork parent unexpectedly has a note.');
	const close = element<HTMLButtonElement>('project-save-close');
	checkOption('project-fail');
	close.click();
	await waitFor(() => snapshot().needsRetry, 'Save and close did not report rollback.');
	checkPoint(snapshot(), parent, 'Live after rollback');
	const disk = await native.readProject();
	requireCondition(
		disk.catalog.revision === branchA.revision,
		'Rollback changed the saved revision.',
	);

	checkOption('project-pause');
	element('project-save').click();
	await waitFor(
		async () => (await native.status()).paused,
		'Retry did not pause the native write.',
	);
	const text = 'Chapter Six continues inland.';
	const second = element<HTMLTextAreaElement>('project-second-chapter');
	second.value = text;
	second.dispatchEvent(new Event('input', { bubbles: true }));
	element('project-edit-second').click();
	await waitFor(
		() => snapshot().revision === parent.revision + 1,
		'Chapter Six edit was not accepted.',
	);
	const branchB = snapshot();
	requireCondition(
		branchB.point === branchA.point + 1 &&
			branchB.authored === parent.authored &&
			branchB.secondChapter === text &&
			branchB.notes.length === 0,
		'Chapter Six edit did not create an independent alternate point.',
	);

	close.click();
	await waitFor(
		() => snapshot().pending && close.disabled,
		'Close did not queue behind the retry.',
	);
	requireCondition(
		snapshot().stored === branchA.revision,
		'Close treated a pending write as stored.',
	);
	const stage: RestartStage = { branchA, branchB, parent };
	sessionStorage.setItem(restartStageKey, JSON.stringify(stage));
	await native.release();
}

function checkPoint(actual: Live, expected: Live, label: string): void {
	requireCondition(actual.point === expected.point, `${label}: wrong history point.`);
	requireCondition(actual.undo === expected.undo, `${label}: wrong Undo depth.`);
	requireCondition(actual.authored === expected.authored, `${label}: different authored chapter.`);
	requireCondition(
		actual.displayed === expected.authored,
		`${label}: different displayed chapter.`,
	);
	requireCondition(
		actual.secondChapter === expected.secondChapter,
		`${label}: different Chapter Six.`,
	);
	checkNotes(actual.notes, expected.notes, label);
}

function checkNotes(actual: Live['notes'], expected: Live['notes'], label: string): void {
	const actualNotes = JSON.stringify(actual);
	const expectedNotes = JSON.stringify(expected);
	requireCondition(actualNotes === expectedNotes, `${label}: different project notes.`);
}

async function verifyRestart({ branchA, branchB, parent }: RestartStage): Promise<void> {
	const opened = snapshot();
	requireCondition(
		opened.revision === branchB.revision && opened.stored === branchB.revision,
		'Restart did not open the committed revision.',
	);
	checkPoint(opened, branchB, 'Fresh open');

	element('project-undo').click();
	await waitFor(
		() => snapshot().revision === opened.revision + 1,
		'Undo did not advance the revision after restart.',
	);
	const undone = snapshot();
	checkPoint(undone, parent, 'Undo after restart');

	element(`project-history-${branchB.point}`).click();
	await waitFor(() => snapshot().point === branchB.point, 'Could not return to the destination.');
	const destination = snapshot();
	checkPoint(destination, branchB, 'Selected destination');

	element(`project-preview-${branchA.point}`).click();
	await waitFor(() => {
		const apply = document.querySelector<HTMLButtonElement>('#project-apply-preview');
		return Boolean(apply && !apply.disabled);
	}, 'The source chapter could not be applied.');
	element('project-apply-preview').click();
	await waitFor(
		() => snapshot().revision === destination.revision + 1,
		'Applying the source chapter did not advance the revision once.',
	);
	const applied = snapshot();
	requireCondition(
		applied.authored === branchA.authored &&
			applied.displayed === branchA.authored &&
			applied.secondChapter === branchB.secondChapter &&
			applied.undo === branchB.undo + 1,
		'Apply did not combine the source Chapter Five and destination Chapter Six in one Undo step.',
	);
	checkNotes(applied.notes, branchA.notes, 'Applied chapter');

	element('project-save').click();
	await waitFor(
		() => !snapshot().busy && snapshot().stored === applied.revision,
		'Applied chapter did not commit.',
	);
	checkReopened(await reopened(), applied);
	await verifyShareReturn();
}

async function verifyShareReturn(): Promise<void> {
	const port = { read: native.readProject, save: native.save };
	const exporter = await ProjectSession.open(port, () => {});
	const copy = exporter.exportShareCopy();
	const paragraph = 'The offline copy adds a final paragraph.';
	const returned = appendShareParagraph(copy, paragraph);
	const recipient = await ProjectSession.open(port, () => {});
	const secondChapter = 'Chapter Six changed after export.';
	recipient.editSecondChapter(secondChapter);
	const review = recipient.reviewShareCopy(returned);
	requireCondition(
		review.status === 'ready',
		'Returned copy did not match the saved starting point.',
	);
	recipient.applyShareCopy(returned);
	await recipient.save({ pause: false, fail: false });
	const fresh = await ProjectSession.open(port, () => {});
	requireCondition(
		fresh.current.doc.textContent.includes(paragraph) &&
			fresh.current.secondChapter === secondChapter,
		'Returned chapter or independent edit was missing from SQLite.',
	);
}

async function pasteRoundTrip(): Promise<'reloading' | 'complete'> {
	const record = sessionStorage.getItem(pasteRestartKey);
	if (record) {
		sessionStorage.removeItem(pasteRestartKey);
		const { before, after } = JSON.parse(record) as { before: Live; after: Live };
		const opened = snapshot();
		requireCondition(
			opened.revision === after.revision && opened.stored === after.revision,
			'Fresh editor did not load the pasted revision.',
		);
		checkPoint(opened, after, 'Paste after restart');
		element('project-undo').click();
		await waitFor(
			() => snapshot().point === before.point,
			'Paste Undo did not return to the starting point.',
		);
		checkPoint(snapshot(), before, 'Paste Undo after restart');
		element('project-redo').click();
		await waitFor(
			() => snapshot().point === after.point,
			'Paste Redo did not return to the saved point.',
		);
		checkPoint(snapshot(), after, 'Paste Redo after restart');
		checkReopened(await reopened(), after);
		return 'complete';
	}

	const before = snapshot();
	const doc = decodeMarkedContent(before.authored);
	const state = EditorState.create({ doc, selection: sampleReplacementRange(doc) });
	const expected = encodeMarkedContent(state.tr.replaceSelection(samplePaste()).doc);
	element('project-paste-sample').click();
	await waitFor(
		() => snapshot().revision === before.revision + 1,
		'Cross-page rich-text paste was not accepted.',
	);
	const after = snapshot();
	requireCondition(
		after.authored === expected &&
			after.displayed === expected &&
			after.undo === 1 &&
			after.point === 1,
		'Pasted chapter or history did not match the unpaginated reference.',
	);
	requireCondition(
		after.secondChapter === before.secondChapter && after.notes.length === 0,
		'Paste changed an unrelated project item.',
	);
	checkReopened(await reopened(), before);
	element('project-save').click();
	const restart = element<HTMLButtonElement>('project-restart');
	await waitFor(
		() => !restart.disabled && snapshot().stored === after.revision,
		'Pasted chapter did not commit.',
	);
	checkReopened(await reopened(), after);
	sessionStorage.setItem(pasteRestartKey, JSON.stringify({ before, after }));
	restart.click();
	return 'reloading';
}

function changeField(id: string, text: string): HTMLTextAreaElement {
	const field = element<HTMLTextAreaElement>(id);
	field.value = text;
	field.dispatchEvent(new Event('input', { bubbles: true }));
	return field;
}

function checkOption(id: string): void {
	const flag = element<HTMLInputElement>(id);
	flag.checked = true;
	flag.dispatchEvent(new Event('change'));
}

async function autosaveTrial(): Promise<void> {
	const initial = snapshot();
	checkOption('project-pause');
	element('project-combine').click();
	await waitFor(
		async () => (await native.status()).paused,
		'Autosave did not reach the paused writer.',
	);
	const captured = snapshot();
	requireCondition(
		captured.revision === initial.revision + 1 && captured.undo === 1,
		'Unexpected first autosave capture.',
	);
	typeFixtureKey('Z');
	await waitFor(
		() => snapshot().revision === captured.revision + 1,
		'Chapter edit during autosave was not accepted.',
	);
	const note = changeField('project-note', 'Edited note during save.');
	element('project-edit-note').click();
	await waitFor(
		() => snapshot().revision === captured.revision + 2,
		'Note edit during autosave did not reach the live view.',
	);
	const latest = snapshot();
	requireCondition(
		latest.revision === captured.revision + 2 &&
			latest.notes[0]?.text === 'Edited note during save.',
		'Note edit during autosave was not accepted.',
	);
	await waitFor(() => snapshot().pending, 'Later edits did not queue an autosave.');
	checkReopened(await reopened(), initial);
	note.focus();
	await native.release();
	await waitFor(
		() => !snapshot().busy && snapshot().stored === latest.revision,
		'Queued autosave did not commit the latest capture.',
	);
	checkPoint(snapshot(), latest, 'Autosave receipt');
	requireCondition(document.activeElement === note, 'Autosave moved focus.');
	checkReopened(await reopened(), latest);

	checkOption('project-fail');
	changeField('project-second-chapter', 'Chapter Six before the rolled-back autosave.');
	element('project-edit-second').click();
	await waitFor(() => snapshot().needsRetry, 'Autosave did not report the injected failure.');
	changeField('project-second-chapter', 'Chapter Six saved after explicit retry.');
	element('project-edit-second').click();
	await waitFor(
		() => snapshot().revision === latest.revision + 2,
		'Edit after the failed save was not accepted.',
	);
	const retry = snapshot();
	await new Promise((resolve) => window.setTimeout(resolve, 1200));
	requireCondition(
		snapshot().needsRetry && !snapshot().busy && snapshot().stored === latest.revision,
		'Autosave retried without an explicit request.',
	);
	const disk = await ProjectSession.open({ read: native.readProject, save: native.save }, () => {});
	const { revision, doc, secondChapter, notes } = disk.current;
	checkReopened(
		{
			revision,
			doc: encodeMarkedContent(doc),
			secondChapter,
			notes: [...notes],
			undoDepth: disk.undoDepth,
		},
		latest,
	);
	element('project-save').click();
	await waitFor(
		() => !snapshot().needsRetry && snapshot().stored === retry.revision,
		'Explicit retry did not commit the latest state.',
	);
	checkReopened(await reopened(), retry);
}

export async function runProjectSessionSmoke(mode: 'manual' | 'paste' | 'autosave'): Promise<void> {
	let error: string | null = null;
	try {
		await waitFor(() => live() !== null, 'Project did not open.');
		if (mode === 'autosave') {
			await autosaveTrial();
		} else if (mode === 'paste') {
			if ((await pasteRoundTrip()) === 'reloading') {
				return;
			}
		} else {
			const stage = sessionStorage.getItem(restartStageKey);
			if (!stage) {
				const branchA = await delayedSaveTrial();
				await commitForkAndRestart(branchA);
				// Only the new document should report success. The native watchdog bounds reload failures.
				return;
			}
			sessionStorage.removeItem(restartStageKey);
			await verifyRestart(JSON.parse(stage) as RestartStage);
		}
	} catch (cause) {
		error = String(cause);
	}
	await window.__TAURI__?.core.invoke('finish_smoke', { error });
}
