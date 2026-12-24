import { TextSelection } from 'prosemirror-state';
import type { EditorView } from 'prosemirror-view';
import { encodeMarkedContent } from '../../../e2e/fixtures/word-processing/layout-marker-model';
import {
	incrementalNative,
	type IncrementalBenchmarkStats,
	type IncrementalCatalog,
	type IncrementalPort,
} from './incremental-protocol';
import type { IncrementalSession } from './incremental-session';
import { invoke } from './protocol';

const chapterId = 'chapter';
const chapterSixId = 'chapter-6';
const noteId = 'research-1';
const earlierDraft = 'An earlier draft ends here';
const itemCount = 77;
const capturedCharacters = 'ABCDEFG';
const laterCharacter = 'Z';
const encoder = new TextEncoder();

type MountedEditor = { session: IncrementalSession; view: EditorView; mountedAt: number };
interface OpenEditor {
	(port: IncrementalPort): Promise<MountedEditor | undefined>;
}

type BodyRead = { point: number; itemId: string };
type InputTiming = { timerDelayMs: number; inputHandlerMs: number };

function check(ok: unknown, message: string): asserts ok {
	if (!ok) {
		throw new Error(message);
	}
}

function bytes(text: string): number {
	return encoder.encode(text).length;
}

function checkBodyRead(reads: readonly BodyRead[], point: number, phase: string): BodyRead {
	const [read] = reads;
	check(
		reads.length === 1 && read.point === point && read.itemId === chapterId,
		`${phase} did not request only Chapter Five at point ${point}.`,
	);
	return read;
}

async function checkPreview(editor: MountedEditor, bodyReads: BodyRead[], seedPoints: number) {
	const { session, view } = editor;
	const active = session.current;
	const state = view.state;
	const revision = session.workingRevision;
	const startupRead = checkBodyRead(bodyReads, seedPoints, 'Startup');
	check(
		view.dom.isConnected &&
			view.editable &&
			view.state.doc === active.doc &&
			active.doc.childCount === 1 &&
			active.point === seedPoints &&
			active.note === undefined,
		'Startup did not mount the active unpaginated editor.',
	);
	const preview = await session.preview(1);
	const previewRead = checkBodyRead(bodyReads.slice(1), 1, 'Preview');
	check(
		preview.point === 1 &&
			!preview.doc.eq(active.doc) &&
			preview.doc.textContent.includes(earlierDraft) &&
			!active.doc.textContent.includes(earlierDraft),
		'Preview did not resolve the earlier authored Chapter Five.',
	);
	check(
		view.state === state &&
			session.current.doc === active.doc &&
			session.current.point === active.point &&
			session.workingRevision === revision,
		'Preview changed the live editor or draft.',
	);
	return { startupRead, previewRead, previewReadMs: preview.readMs };
}

function prepareInput(view: EditorView, character: string): ClipboardEvent {
	const doc = view.state.doc;
	const start = TextSelection.atStart(doc).from;
	const selection = TextSelection.create(doc, start, start + 1);
	view.dispatch(view.state.tr.setSelection(selection));
	view.focus();
	// Exercise ProseMirror's paste handler without reading or writing the system clipboard.
	const clipboardData = new DataTransfer();
	clipboardData.setData('text/plain', character);
	return new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true });
}

function replaceFirst(view: EditorView, character: string): void {
	const event = prepareInput(view, character);
	view.dom.dispatchEvent(event);
}

function scheduleInput(view: EditorView, event: ClipboardEvent): Promise<InputTiming> {
	return new Promise((resolve) => {
		const queuedAt = performance.now();
		function deliver(): void {
			const startedAt = performance.now();
			view.dom.dispatchEvent(event);
			resolve({
				timerDelayMs: startedAt - queuedAt,
				inputHandlerMs: performance.now() - startedAt,
			});
		}
		window.setTimeout(deliver, 0);
	});
}

async function waitForPause(session: IncrementalSession): Promise<void> {
	const deadline = performance.now() + 5000;
	while (session.busy) {
		const { paused } = await incrementalNative.status();
		if (paused) {
			return;
		}
		check(performance.now() < deadline, 'Native write did not pause before commit.');
		await new Promise((resolve) => window.setTimeout(resolve, 10));
	}
	throw new Error('Save settled without an observed native pause.');
}

function domSelection(view: EditorView) {
	const selection = window.getSelection();
	check(
		selection?.anchorNode &&
			selection.focusNode &&
			view.dom.contains(selection.anchorNode) &&
			view.dom.contains(selection.focusNode),
		'Expected a DOM selection inside the editor.',
	);
	return {
		anchor: selection.anchorNode,
		anchorOffset: selection.anchorOffset,
		focus: selection.focusNode,
		focusOffset: selection.focusOffset,
	};
}

async function saveWithLaterInput(
	{ session, view }: MountedEditor,
	probeEvent?: ClipboardEvent,
	whilePaused?: () => Promise<void>,
) {
	const captured = session.current.doc;
	const revision = session.workingRevision;
	const previousPoint = session.storedPoint;
	const options = { pause: true, fail: false };
	const probe = probeEvent && scheduleInput(view, probeEvent);
	const startedAt = performance.now();
	const saving = session.save(options);
	const saveCallMs = performance.now() - startedAt;
	// Observe rejections while coordinating the pause. Await the original promise to report them.
	void saving.catch(() => {});
	const input = await probe;
	if (!session.busy) {
		await saving;
	}
	await waitForPause(session);

	let liveState;
	let before;
	try {
		if (!probeEvent) {
			replaceFirst(view, laterCharacter);
		}
		liveState = view.state;
		check(
			session.workingRevision === revision + 1 &&
				session.current.doc === liveState.doc &&
				!liveState.doc.eq(captured) &&
				liveState.doc.textContent.startsWith(laterCharacter) &&
				document.activeElement === view.dom,
			'Controlled input did not reach the focused live editor before release.',
		);
		before = domSelection(view);
		await whilePaused?.();
	} finally {
		await incrementalNative.release();
	}
	await saving;
	const after = domSelection(view);
	check(
		view.state === liveState &&
			document.activeElement === view.dom &&
			before.anchor === after.anchor &&
			before.anchorOffset === after.anchorOffset &&
			before.focus === after.focus &&
			before.focusOffset === after.focusOffset &&
			session.current.doc === liveState.doc &&
			session.workingRevision === revision + 1 &&
			session.storedWorkingRevision === revision,
		'The save receipt changed the newer edit, focus or selection, or marked the newer edit saved.',
	);
	const receipt = session.lastSave;
	check(
		receipt?.point === previousPoint + 1 && receipt.parent === previousPoint,
		'Save did not append one point.',
	);
	const catalog = await incrementalNative.catalog();
	const chapter = await incrementalNative.body(catalog.point, chapterId);
	const expected = encodeMarkedContent(captured);
	check(
		catalog.point === receipt.point &&
			catalog.savedPoint === receipt.point &&
			catalog.parent === previousPoint &&
			catalog.revision === receipt.revision &&
			catalog.items.length === itemCount &&
			chapter.version === receipt.point &&
			chapter.text === expected,
		'Disk did not contain exactly the captured Chapter Five and its new point.',
	);
	return { input, saveCallMs, receipt, catalog, chapterBytes: bytes(expected) };
}

function chapterSix(catalog: IncrementalCatalog) {
	const item = catalog.items.find(({ id }) => id === chapterSixId);
	check(item, 'Missing Chapter Six placement.');
	return item;
}

async function groupedWarmup(editor: MountedEditor) {
	const { session } = editor;
	const original = await incrementalNative.catalog();
	const originalChapter = await incrementalNative.body(original.point, chapterId);
	const originalNote = await incrementalNative.body(original.point, noteId);
	const originalSix = chapterSix(original);
	const phrase = 'The ferry waits until dawn. ';
	const note = 'Check the new ferry departure time.';
	// The seed paths can add different amounts of prose to Chapter Five. Use the grouped paragraph
	// to bring both measured workloads to the same encoded chapter size without editing that prose.
	const initialBytes = bytes(encodeMarkedContent(session.current.doc));
	const padding = 16 * 1024 - initialBytes;
	check(padding >= phrase.length, `The seed chapter (${initialBytes} bytes) is too large to pad.`);
	const text = phrase.repeat(Math.ceil(padding / phrase.length)).slice(0, padding);
	const revision = session.workingRevision;
	session.groupEdit(text, note);
	check(session.workingRevision === revision + 1, 'The grouped action did not stage one revision.');

	async function checkUncommitted(): Promise<void> {
		const catalog = await incrementalNative.catalog();
		const chapter = await incrementalNative.body(catalog.point, chapterId);
		const note = await incrementalNative.body(catalog.point, noteId);
		const six = chapterSix(catalog);
		check(
			catalog.point === original.point &&
				catalog.revision === original.revision &&
				chapter.text === originalChapter.text &&
				note.text === originalNote.text &&
				six.parentId === originalSix.parentId &&
				six.position === originalSix.position,
			'The grouped write became visible before release.',
		);
	}

	const saved = await saveWithLaterInput(editor, undefined, checkUncommitted);
	const savedNote = await incrementalNative.body(saved.catalog.point, noteId);
	const savedSix = chapterSix(saved.catalog);
	const siblings = original.items.filter(({ parentId }) => parentId === 'book-b');
	const lastPosition = Math.max(-1, ...siblings.map(({ position }) => position));
	check(
		saved.receipt.bodyWrites === 2 &&
			saved.receipt.placementWrites === 1 &&
			savedNote.text === note &&
			savedNote.version === saved.catalog.point &&
			savedSix.parentId === 'book-b' &&
			savedSix.position === lastPosition + 1 &&
			savedSix.bodyVersion === originalSix.bodyVersion,
		'Grouped save did not commit exactly the two bodies and the Chapter Six move.',
	);
	return { bodyBytes: saved.chapterBytes + bytes(note), chapterBytes: saved.chapterBytes };
}

async function idleInput({ session, view }: MountedEditor, capturedCharacter: string) {
	replaceFirst(view, capturedCharacter);
	const event = prepareInput(view, laterCharacter);
	const revision = session.workingRevision;
	const input = await scheduleInput(view, event);
	check(
		!session.busy &&
			session.workingRevision === revision + 1 &&
			session.current.doc === view.state.doc &&
			view.state.doc.textContent.startsWith(laterCharacter),
		'Idle probe did not exercise the same editor input.',
	);
	return input;
}

async function chapterSample(editor: MountedEditor, character: string, chapterBytes: number) {
	const { session, view } = editor;
	replaceFirst(view, character);
	check(
		session.current.doc.textContent.startsWith(character),
		'Could not stage the measured chapter edit.',
	);
	const laterPaste = prepareInput(view, laterCharacter);
	const {
		input,
		saveCallMs,
		receipt,
		chapterBytes: committedBytes,
	} = await saveWithLaterInput(editor, laterPaste);
	check(
		input &&
			receipt.bodyWrites === 1 &&
			receipt.placementWrites === 0 &&
			committedBytes === chapterBytes,
		'The chapter-only sample did not append one equal-size body without a placement change.',
	);
	return {
		...input,
		saveCallMs,
		captureMs: receipt.captureMs,
		writeMs: receipt.writeMs,
		commitMs: receipt.commitMs,
		bridgeOverheadMs: receipt.bridgeOverheadMs,
		roundTripMs: receipt.roundTripMs,
		pauseMs: receipt.pauseMs,
	};
}

function growth(
	before: IncrementalBenchmarkStats,
	after: IncrementalBenchmarkStats,
	appends: number,
	bodies: number,
	bodyBytes: number,
) {
	const logical = {
		points: after.points - before.points,
		items: after.items - before.items,
		bodies: after.bodies - before.bodies,
		references: after.references - before.references,
		bodyBytes: after.bodyBytes - before.bodyBytes,
	};
	check(
		logical.points === appends &&
			logical.items === 0 &&
			logical.bodies === bodies &&
			logical.references === appends * itemCount &&
			logical.bodyBytes === bodyBytes,
		`Unexpected logical growth: ${JSON.stringify(logical)}.`,
	);
	return {
		logical,
		storageGrowth: {
			databaseBytes: after.databaseBytes - before.databaseBytes,
			walBytes: after.walBytes - before.walBytes,
			pageBytes: after.pageBytes - before.pageBytes,
		},
	};
}

function summarize<Key extends string>(
	samples: readonly Record<Key, number>[],
	keys: readonly Key[],
) {
	const metrics = keys.map((key) => {
		const sorted = samples.map((sample) => sample[key]).sort((a, b) => a - b);
		return [key, { median: sorted[Math.floor(sorted.length / 2)], max: sorted[sorted.length - 1] }];
	});
	return Object.fromEntries(metrics);
}

async function measure(seedPoints: number, openEditor: OpenEditor) {
	check(seedPoints === 61 || seedPoints === 601, 'Unsupported incremental benchmark size.');
	const bodyReads: BodyRead[] = [];
	const port: IncrementalPort = {
		...incrementalNative,
		body(point, itemId) {
			bodyReads.push({ point, itemId });
			return incrementalNative.body(point, itemId);
		},
	};
	const startedAt = performance.now();
	const editor = await openEditor(port);
	check(editor, 'Incremental benchmark editor did not mount.');
	const readyMs = editor.mountedAt - startedAt;
	const audit = await checkPreview(editor, bodyReads, seedPoints);

	// Aggregate queries can scan history. Keep them outside all timed operations.
	const seed = await incrementalNative.benchmarkStats();
	check(
		seed.points === seedPoints &&
			seed.items === itemCount &&
			seed.references === seedPoints * itemCount,
		'The benchmark seed has unexpected catalog or history counts.',
	);
	const warmup = await groupedWarmup(editor);
	const warmed = await incrementalNative.benchmarkStats();
	const grouped = growth(seed, warmed, 1, 2, warmup.bodyBytes);

	const idle = [];
	const saving = [];
	for (let i = 0; i < capturedCharacters.length; i++) {
		const character = capturedCharacters[i];
		// Each probe replaces the same character in the same chapter. Rotate which probe runs first.
		if (i % 2 === 0) {
			idle.push(await idleInput(editor, character));
			saving.push(await chapterSample(editor, character, warmup.chapterBytes));
		} else {
			saving.push(await chapterSample(editor, character, warmup.chapterBytes));
			idle.push(await idleInput(editor, character));
		}
	}
	const final = await incrementalNative.benchmarkStats();
	const chapterOnly = growth(
		warmed,
		final,
		saving.length,
		saving.length,
		saving.length * warmup.chapterBytes,
	);
	return {
		seedPoints,
		samples: saving.length,
		chapterBytes: warmup.chapterBytes,
		startup: { ...editor.session.startup, readyMs, bodyRead: audit.startupRead },
		preview: { readMs: audit.previewReadMs, bodyRead: audit.previewRead },
		idleMs: summarize(idle, ['timerDelayMs', 'inputHandlerMs']),
		savingMs: summarize(saving, [
			'timerDelayMs',
			'inputHandlerMs',
			'saveCallMs',
			'captureMs',
			'writeMs',
			'commitMs',
			'bridgeOverheadMs',
			'roundTripMs',
			'pauseMs',
		]),
		seed,
		grouped,
		chapterOnly,
	};
}

export async function runIncrementalSessionBenchmark(
	seedPoints: number,
	openEditor: OpenEditor,
): Promise<void> {
	let error: string | null = null;
	let measurements: string | null = null;
	try {
		const report = await measure(seedPoints, openEditor);
		const json = JSON.stringify(report);
		check(bytes(json) <= 4096, 'Benchmark measurements exceeded the finish_smoke byte limit.');
		measurements = json;
	} catch (cause) {
		error = String(cause);
	}
	await invoke('finish_smoke', { error, measurements });
}
