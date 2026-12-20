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
	undo: number;
	redo: number;
	busy: boolean;
	needsRetry: boolean;
	selection: { anchor: number; head: number };
	pages: number;
};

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
	requireCondition(opened.undoDepth === 0, 'Reopen inherited the live Undo path.');
}

function typeFixtureKey(): void {
	element('project-keyboard').click();
	const editor = document.querySelector<HTMLElement>('.ProseMirror');
	if (!editor) {
		throw new Error('Chapter projection did not open.');
	}
	// A controlled keypress in the real WebView. The browser suite uses actual keyboard input.
	const event = new KeyboardEvent('keypress', { key: 'Z', bubbles: true, cancelable: true });
	Object.defineProperty(event, 'charCode', { value: 90 });
	editor.dispatchEvent(event);
}

async function smoke(): Promise<void> {
	await waitFor(() => live() !== null, 'Project did not open.');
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
	typeFixtureKey();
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
}

export async function runProjectSessionSmoke(): Promise<void> {
	let error: string | null = null;
	try {
		await smoke();
	} catch (cause) {
		error = String(cause);
	}
	await window.__TAURI__?.core.invoke('finish_smoke', { error });
}
