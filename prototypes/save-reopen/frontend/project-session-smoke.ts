import { native } from './protocol';

type Opened = {
	revision: number;
	doc: string;
	notes: { text: string }[];
	undoDepth: number;
};
type Live = {
	revision: number;
	stored: number;
	authored: string;
	displayed: string;
	notes: { text: string }[];
	point: number;
	undo: number;
	redo: number;
	busy: boolean;
	needsRetry: boolean;
	selection: { anchor: number; head: number };
	pages: number;
};

type RestartStage = { branchA: Live; branchB: Live; parent: Live };
const restartStageKey = 'project-session-smoke-restart';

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
	requireCondition(opened.notes[0]?.text === expected.notes[0]?.text, 'Reopened a different note.');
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
	requireCondition(initial.pages > 1 && initial.notes.length === 0, 'Unexpected seed project.');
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
	element('project-undo').click();
	await waitFor(
		() => snapshot().revision === branchA.revision + 1,
		'Undo did not return to the fork parent.',
	);
	const parent = snapshot();
	requireCondition(parent.point === branchA.point - 1, 'Fork parent was not the prior point.');
	typeFixtureKey('Q');
	await waitFor(
		() => snapshot().revision === parent.revision + 1,
		'Alternate keyboard input was not accepted.',
	);
	const branchB = snapshot();
	requireCondition(
		branchB.point === branchA.point + 1 && branchB.authored.includes('Q'),
		'Keyboard edit did not create the alternate point.',
	);

	const restart = element<HTMLButtonElement>('project-restart');
	element('project-save').click();
	await waitFor(
		() => !restart.disabled && snapshot().stored === branchB.revision,
		'Alternate point did not commit or the project was not clean for restart.',
	);
	const stage: RestartStage = { branchA, branchB, parent };
	sessionStorage.setItem(restartStageKey, JSON.stringify(stage));
	restart.click();
}

function checkPoint(actual: Live, expected: Live, label: string): void {
	requireCondition(actual.point === expected.point, `${label}: wrong history point.`);
	requireCondition(actual.undo === expected.undo, `${label}: wrong Undo depth.`);
	requireCondition(actual.authored === expected.authored, `${label}: different authored chapter.`);
	requireCondition(
		actual.displayed === expected.authored,
		`${label}: different displayed chapter.`,
	);
	const actualNotes = JSON.stringify(actual.notes);
	const expectedNotes = JSON.stringify(expected.notes);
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

	const alternate = element<HTMLButtonElement>(`project-history-${branchA.point}`);
	await waitFor(() => !alternate.disabled, 'Alternate point could not be selected.');
	alternate.click();
	await waitFor(
		() => snapshot().revision === undone.revision + 1,
		'Switching to the alternate point did not advance the revision.',
	);
	const restored = snapshot();
	checkPoint(restored, branchA, 'Switched alternate');

	element('project-save').click();
	await waitFor(
		() => !snapshot().busy && snapshot().stored === restored.revision,
		'Restored alternate did not commit.',
	);
	checkReopened(await reopened(), restored);
}

export async function runProjectSessionSmoke(): Promise<void> {
	let error: string | null = null;
	try {
		await waitFor(() => live() !== null, 'Project did not open.');
		const stage = sessionStorage.getItem(restartStageKey);
		if (!stage) {
			const branchA = await delayedSaveTrial();
			await commitForkAndRestart(branchA);
			// Only the new document should report success. The native watchdog bounds reload failures.
			return;
		}
		sessionStorage.removeItem(restartStageKey);
		await verifyRestart(JSON.parse(stage) as RestartStage);
	} catch (cause) {
		error = String(cause);
	}
	await window.__TAURI__?.core.invoke('finish_smoke', { error });
}
