import { baseKeymap } from 'prosemirror-commands';
import { keymap } from 'prosemirror-keymap';
import { EditorState } from 'prosemirror-state';
import type { Transaction } from 'prosemirror-state';
import { EditorView } from 'prosemirror-view';
import 'prosemirror-view/style/prosemirror.css';
import { runDesktopSmoke } from './desktop-smoke';
import { decodePayload, MAX_DOCUMENT_SIZE, readDocument } from './document';
import { checkCatalog, checkPayload, native, PROSEMIRROR_FORMAT } from './protocol';
import type { Catalog, Item } from './protocol';
import { SaveLane } from './save-lane';
import './style.css';

function element<T extends HTMLElement = HTMLElement>(id: string): T {
	const found = document.getElementById(id);
	if (!found) {
		throw new Error(`Missing fixture element ${id}.`);
	}
	return found as T;
}

const currentRevision = element('current-revision');
const storedRevision = element('stored-revision');
const saveButton = element<HTMLButtonElement>('save');
const pause = element<HTMLInputElement>('pause');
const fail = element<HTMLInputElement>('fail');
const nativeResult = element('native-result');
const saveResult = element('save-result');
const timings = element('timings');
const outline = element('outline');
const move = element<HTMLButtonElement>('move');
const references = element('references');
const editor = element('editor');
const editorHeading = element('editor-heading');
const editorStatus = element('editor-status');
const inspectCatalog = element<HTMLButtonElement>('inspect-catalog');
const inspectPayload = element<HTMLButtonElement>('inspect-payload');
const diskCatalog = element('disk-catalog');
const diskPayload = element('disk-payload');

let catalog: Catalog;
let lane: SaveLane;
let view: EditorView | undefined;
let selectedId: string | undefined;
let selectionToken = 0;
let inspectingPayload = false;
const states = new Map<string, EditorState>();
const loading = new Map<string, Promise<EditorState>>();
const editorPlugins = [keymap(baseKeymap)];

function renderSave(): void {
	currentRevision.textContent = String(catalog.revision);
	storedRevision.textContent = String(lane.storedRevision);
	const dirty = catalog.revision !== lane.storedRevision;
	saveButton.disabled = !lane.busy && !dirty && !lane.needsRetry;
	saveButton.textContent = lane.needsRetry && !lane.busy ? 'Retry save' : 'Save snapshot';
	const intent = lane.pending ? ' A save is queued.' : '';
	const unsaved = dirty ? ' Live changes are not all stored.' : '';
	saveResult.textContent = `${lane.message}${intent}${unsaved}`;
	const timing = lane.timing;
	if (timing) {
		const write = timing.writeMs === undefined ? 'unavailable' : `${timing.writeMs.toFixed(2)} ms`;
		timings.textContent = `Preparation: ${timing.preparationMs.toFixed(2)} ms · Invoke round trip: ${timing.roundTripMs.toFixed(2)} ms · Native write: ${write}`;
	} else {
		timings.textContent = '';
	}
}

function childrenOf(parentId: string | null): Item[] {
	const children = catalog.items.filter((item) => item.parentId === parentId);
	children.sort((left, right) => left.position - right.position || left.id.localeCompare(right.id));
	return children;
}

function buildOutline(parentId: string | null): HTMLUListElement {
	const list = document.createElement('ul');
	for (const item of childrenOf(parentId)) {
		const row = document.createElement('li');
		const button = document.createElement('button');
		button.type = 'button';
		button.textContent = item.title;
		button.dataset.item = item.id;
		button.addEventListener('click', () => void selectItem(item));
		row.append(button);
		const children = buildOutline(item.id);
		if (children.childElementCount > 0) {
			row.append(children);
		}
		list.append(row);
	}
	return list;
}

function renderSelection(): void {
	for (const button of outline.querySelectorAll('button[data-item]')) {
		if ((button as HTMLButtonElement).dataset.item === selectedId) {
			button.setAttribute('aria-current', 'true');
		} else {
			button.removeAttribute('aria-current');
		}
	}
	const selected = catalog.items.find((item) => item.id === selectedId);
	inspectPayload.disabled = inspectingPayload || !selected?.format;
}

function renderOutline(): void {
	outline.replaceChildren(buildOutline(null));
	renderSelection();
	const scene = catalog.items.find((item) => item.id === 'scene-1');
	const destinationId = scene?.parentId === 'work-b' ? 'chapter' : 'work-b';
	const destination = catalog.items.find((item) => item.id === destinationId);
	move.disabled = !scene || !destination;
	if (scene && destination) {
		move.textContent = `Move ${scene.title} to ${destination.title}`;
	}
}

function renderReferences(): void {
	for (const link of catalog.references) {
		const row = document.createElement('li');
		row.textContent = `${link.sourceId} → ${link.targetId}`;
		references.append(row);
	}
}

function updateCatalog(items = catalog.items): void {
	catalog = { ...catalog, items, revision: catalog.revision + 1 };
	renderSave();
}

function moveScene(): void {
	const scene = catalog.items.find((item) => item.id === 'scene-1');
	if (!scene) {
		return;
	}
	const parentId = scene.parentId === 'work-b' ? 'chapter' : 'work-b';
	const source = childrenOf(scene.parentId).filter((item) => item.id !== scene.id);
	const destination = childrenOf(parentId);
	const replacement = new Map<string, Item>();
	for (const [position, item] of source.entries()) {
		replacement.set(item.id, { ...item, position });
	}
	destination.push({ ...scene, parentId });
	for (const [position, item] of destination.entries()) {
		replacement.set(item.id, { ...item, position });
	}
	const items = catalog.items.map((item) => replacement.get(item.id) ?? item);
	updateCatalog(items);
	renderOutline();
}

async function fetchEditorState(id: string): Promise<EditorState> {
	const payload = await native.readPayload(id);
	checkPayload(payload, id);
	const doc = readDocument(payload);
	const state = EditorState.create({ doc, plugins: editorPlugins });
	states.set(id, state);
	lane.rememberLoaded(id, doc);
	return state;
}

async function editorStateFor(id: string): Promise<EditorState> {
	const state = states.get(id);
	if (state) {
		return state;
	}
	const existing = loading.get(id);
	if (existing) {
		return existing;
	}
	const pending = fetchEditorState(id);
	loading.set(id, pending);
	try {
		return await pending;
	} finally {
		loading.delete(id);
	}
}

function mountEditor(id: string, state: EditorState): void {
	const mounted = new EditorView(editor, {
		state,
		attributes: { role: 'textbox', 'aria-label': 'Document text', 'aria-multiline': 'true' },
		dispatchTransaction,
	});
	view = mounted;

	function dispatchTransaction(transaction: Transaction): void {
		if (transaction.docChanged && transaction.doc.content.size > MAX_DOCUMENT_SIZE) {
			editorStatus.textContent = 'Edit refused: document exceeds the fixture size limit.';
			return;
		}
		const next = mounted.state.apply(transaction);
		states.set(id, next);
		mounted.updateState(next);
		if (transaction.docChanged) {
			editorStatus.textContent = '';
			updateCatalog();
		}
	}
}

async function selectItem(item: Item): Promise<void> {
	if (selectedId === item.id && view) {
		view.focus();
		return;
	}
	selectionToken++;
	const token = selectionToken;
	selectedId = item.id;
	view?.destroy();
	view = undefined;
	editorHeading.textContent = item.title;
	renderSelection();
	if (item.format !== PROSEMIRROR_FORMAT || item.formatVersion !== 1) {
		editorStatus.textContent = item.format
			? 'No editor for this format. Saving leaves its bytes unchanged.'
			: 'This item has no text payload.';
		return;
	}

	editorStatus.textContent = 'Loading selected document…';
	try {
		const state = await editorStateFor(item.id);
		if (token === selectionToken) {
			mountEditor(item.id, state);
			editorStatus.textContent = '';
		}
	} catch (error) {
		if (token === selectionToken) {
			editorStatus.textContent = `Cannot open text: ${String(error)}`;
		}
	}
}

function* currentDocuments() {
	for (const [id, state] of states) {
		yield [id, state.doc] as const;
	}
}

function takeOptions() {
	const options = { pause: pause.checked, fail: fail.checked };
	pause.checked = false;
	fail.checked = false;
	nativeResult.textContent = '';
	return options;
}

async function open(): Promise<void> {
	try {
		catalog = await native.readCatalog();
		checkCatalog(catalog);
		lane = new SaveLane(catalog.revision, {
			catalog: () => catalog,
			documents: currentDocuments,
			takeOptions,
			onChange: renderSave,
		});
		renderOutline();
		renderReferences();
		renderSave();
	} catch (error) {
		saveResult.textContent = `Cannot open catalog: ${String(error)}`;
	}
}

async function checkNativeStatus(): Promise<void> {
	try {
		const status = await native.status();
		nativeResult.textContent = status.paused ? 'Native write paused.' : 'No paused native write.';
	} catch (error) {
		nativeResult.textContent = String(error);
	}
}

async function resumeNativeWrite(): Promise<void> {
	try {
		const status = await native.status();
		if (!status.paused) {
			nativeResult.textContent = 'No paused native write. Check again once the write starts.';
			return;
		}
		await native.release();
		nativeResult.textContent = 'Native write released.';
	} catch (error) {
		nativeResult.textContent = String(error);
	}
}

async function readStoredCatalog(): Promise<void> {
	inspectCatalog.disabled = true;
	try {
		const disk = await native.readCatalog();
		checkCatalog(disk);
		diskCatalog.textContent = JSON.stringify(disk, null, 2);
	} catch (error) {
		diskCatalog.textContent = String(error);
	} finally {
		inspectCatalog.disabled = false;
	}
}

async function readStoredPayload(): Promise<void> {
	const item = catalog.items.find(({ id }) => id === selectedId);
	if (!item?.format) {
		return;
	}
	inspectingPayload = true;
	renderSelection();
	try {
		const payload = await native.readPayload(item.id);
		checkPayload(payload, item.id);
		if (item.format === PROSEMIRROR_FORMAT && item.formatVersion === 1) {
			diskPayload.textContent = `${item.id}: ${decodePayload(payload)}`;
		} else {
			const preview = payload.bytes.slice(0, 64);
			const hex = preview.map((byte) => byte.toString(16).padStart(2, '0'));
			const suffix = payload.bytes.length > preview.length ? ' …' : '';
			diskPayload.textContent = `${item.id}: ${payload.bytes.length} bytes · ${hex.join(' ')}${suffix}`;
		}
	} catch (error) {
		diskPayload.textContent = String(error);
	} finally {
		inspectingPayload = false;
		renderSelection();
	}
}

function handleSaveShortcut(event: KeyboardEvent): void {
	if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's' && !event.altKey) {
		event.preventDefault();
		if (!event.repeat && !saveButton.disabled) {
			void lane.request();
		}
	}
}

saveButton.addEventListener('click', () => void lane.request());
move.addEventListener('click', moveScene);
element('native-status').addEventListener('click', () => void checkNativeStatus());
element('resume').addEventListener('click', () => void resumeNativeWrite());
inspectCatalog.addEventListener('click', () => void readStoredCatalog());
inspectPayload.addEventListener('click', () => void readStoredPayload());
window.addEventListener('keydown', handleSaveShortcut);
void open();
if (window.__WIDE_FIXTURE_SMOKE__) {
	void runDesktopSmoke();
}
