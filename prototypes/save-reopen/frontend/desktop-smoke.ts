import { decodePayload } from './document';
import { native } from './protocol';

const BEFORE = 'Captured before native pause.';
const DURING = 'Edited during native pause.';

function requireCondition(ok: boolean, message: string): void {
	if (!ok) {
		throw new Error(message);
	}
}

async function waitFor(check: () => boolean | Promise<boolean>, message: string): Promise<void> {
	const deadline = performance.now() + 5000;
	while (!(await check())) {
		if (performance.now() >= deadline) {
			throw new Error(message);
		}
		await new Promise((resolve) => window.setTimeout(resolve, 25));
	}
}

function button(selector: string): HTMLButtonElement {
	const match = document.querySelector<HTMLButtonElement>(selector);
	if (!match) {
		throw new Error(`Missing fixture control: ${selector}`);
	}
	return match;
}

function revision(id: string): number {
	return Number(document.getElementById(id)?.textContent);
}

function insert(text: string): void {
	const editor = document.querySelector<HTMLElement>('.ProseMirror');
	if (!editor) {
		throw new Error('Fixture editor did not open.');
	}
	editor.focus();
	requireCondition(
		document.execCommand('insertText', false, text),
		'Editor rejected fixture input.',
	);
}

async function run(): Promise<void> {
	await waitFor(() => revision('stored-revision') === 1, 'Catalog never opened.');
	button('[data-item="chapter"]').click();
	await waitFor(() => document.querySelector('.ProseMirror') !== null, 'Document never opened.');
	insert(BEFORE);
	await waitFor(() => revision('current-revision') === 2, 'First edit did not reach the model.');
	const pause = document.querySelector<HTMLInputElement>('#pause');
	if (!pause) {
		throw new Error('Missing native pause control.');
	}
	pause.checked = true;
	button('#save').click();
	await waitFor(async () => (await native.status()).paused, 'Native write never paused.');
	insert(DURING);
	await waitFor(
		() => revision('current-revision') === 3,
		'Concurrent edit did not reach the model.',
	);
	button('#move').click();
	requireCondition(revision('current-revision') === 4, 'Move did not reach the model.');
	requireCondition((await native.readCatalog()).revision === 1, 'The paused write became visible.');
	button('#resume').click();
	await waitFor(() => revision('stored-revision') === 2, 'Captured revision did not commit.');
	const captured = await native.readCatalog();
	const capturedText = decodePayload(await native.readPayload('chapter'));
	requireCondition(captured.revision === 2, 'Fresh read did not find the captured revision.');
	requireCondition(
		captured.items.find(({ id }) => id === 'scene-1')?.parentId === 'chapter',
		'The move leaked into the earlier snapshot.',
	);
	requireCondition(
		capturedText.includes(BEFORE) && !capturedText.includes(DURING),
		'The edit leaked into the earlier snapshot.',
	);
	requireCondition(
		revision('current-revision') === 4,
		'Save completion replaced the live revision.',
	);
	button('#save').click();
	await waitFor(() => revision('stored-revision') === 4, 'The next revision did not commit.');
}

export async function runDesktopSmoke(): Promise<void> {
	let error: string | null = null;
	try {
		await run();
	} catch (cause) {
		error = String(cause);
	}
	await window.__TAURI__?.core.invoke('finish_smoke', { error });
}
