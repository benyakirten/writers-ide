import type { Node } from 'prosemirror-model';
import type { EditorView } from 'prosemirror-view';
import {
	incrementalNative,
	type IncrementalBody,
	type IncrementalLoadProfile,
	type IncrementalPort,
} from './incremental-protocol';
import type { ChapterLoadObservation, IncrementalSession } from './incremental-session';
import { invoke } from './protocol';

const activePoint = 61;
const historicalPoint = 1;
const chapterId = 'chapter';
const activeEnding = 'After the explicit page break.';
const historicalEnding = 'An earlier draft ends here, after the explicit page break.';
const workloads = {
	baseline: { items: 77, minBytes: 8 * 1024, maxBytes: 13 * 1024 },
	chapter: { items: 77, minBytes: 960 * 1024, maxBytes: 1088 * 1024 },
	outline: { items: 2077, minBytes: 8 * 1024, maxBytes: 13 * 1024 },
} as const;
const encoder = new TextEncoder();
const rawDecoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
const rawHeaderBytes = 24;
const maxRawBodyBytes = 4 * 1024 * 1024;
const maxSafeId = BigInt(Number.MAX_SAFE_INTEGER);

type MountTiming = {
	editorStateMs: number;
	editorViewMountMs: number;
	outlineDomFlushInclusiveMs: number;
};
type MountedEditor = {
	session: IncrementalSession;
	view: EditorView;
	mountedAt: number;
	mountTiming?: MountTiming;
};
type PreviewResult = {
	doc: Node;
	point: number;
	readMs: number;
	previewTextAndDomFlushInclusiveMs: number;
};
interface OpenEditor {
	(port: IncrementalPort, observation: ChapterLoadObservation): Promise<MountedEditor | undefined>;
}
interface PreviewOld {
	(observation: ChapterLoadObservation): Promise<PreviewResult | undefined>;
}

type Transport = 'json' | 'raw';
type RawBodyRead = { bytes: Uint8Array; receiveMs: number; unpackMs: number };
type BodyRead = { kind: 'body'; point: number; itemId: string; raw?: RawBodyRead };
type Read = { kind: 'catalog'; point?: number } | BodyRead;

function check(ok: unknown, message: string): asserts ok {
	if (!ok) {
		throw new Error(message);
	}
}

async function readRawBody(request: BodyRead): Promise<IncrementalBody> {
	const { point, itemId } = request;
	check(
		Number.isSafeInteger(point) && point > 0 && itemId === chapterId,
		'Raw load requires a positive safe point ID and Chapter Five.',
	);
	const start = performance.now();
	const buffer = await invoke<unknown>('incremental_load_body_raw', { point, itemId });
	const received = performance.now();
	check(buffer instanceof ArrayBuffer, 'Expected an ArrayBuffer for the raw Chapter Five body.');
	check(buffer.byteLength >= rawHeaderBytes, 'Truncated raw Chapter Five body header.');
	const length = buffer.byteLength - rawHeaderBytes;
	check(length > 0 && length <= maxRawBodyBytes, 'Invalid raw Chapter Five body length.');
	const header = new DataView(buffer, 0, rawHeaderBytes);
	const echoedPoint = header.getBigUint64(0, true);
	const version = header.getBigUint64(8, true);
	const readMs = header.getFloat64(16, true);
	check(echoedPoint === BigInt(point), 'Raw Chapter Five body did not echo the requested point.');
	check(version > 0n && version <= maxSafeId, 'Invalid raw Chapter Five body version ID.');
	check(Number.isFinite(readMs) && readMs >= 0, 'Invalid raw Chapter Five body read time.');
	const bytes = new Uint8Array(buffer, rawHeaderBytes);
	let text: string;
	try {
		text = rawDecoder.decode(bytes);
	} catch (cause) {
		throw new Error('Raw Chapter Five body is not valid UTF-8.', { cause });
	}
	request.raw = { bytes, receiveMs: received - start, unpackMs: performance.now() - received };
	return { version: Number(version), text, readMs };
}

function recordReads(reads: Read[], transport: Transport): IncrementalPort {
	return {
		...incrementalNative,
		catalog(point) {
			reads.push({ kind: 'catalog', point });
			return incrementalNative.catalog(point);
		},
		body(point, itemId) {
			const request: BodyRead = { kind: 'body', point, itemId };
			reads.push(request);
			return transport === 'raw' ? readRawBody(request) : incrementalNative.body(point, itemId);
		},
	};
}

function reportRead(
	[catalogRequest, bodyRequest]: readonly Read[],
	point: number,
	workload: (typeof workloads)[IncrementalLoadProfile],
	{ catalog, body, decodeMs }: ChapterLoadObservation,
) {
	const isActive = point === activePoint;
	check(
		catalogRequest?.kind === 'catalog' &&
			catalogRequest.point === (isActive ? undefined : point) &&
			catalog?.result.point === point &&
			catalog.result.savedPoint === activePoint &&
			catalog.result.items.length === workload.items,
		`Unexpected catalog request, point or item count for point ${point}.`,
	);
	check(
		body &&
			bodyRequest?.kind === 'body' &&
			bodyRequest.point === point &&
			bodyRequest.itemId === chapterId,
		`Expected only a Chapter Five body request for point ${point}.`,
	);
	const raw = bodyRequest.raw;
	const bodyBytes = raw?.bytes.length ?? encoder.encode(body.result.text).length;
	const version = isActive ? 44 : historicalPoint; // Point 44 is the last active Chapter Five edit.
	check(
		body.result.version === version &&
			bodyBytes >= workload.minBytes &&
			bodyBytes <= workload.maxBytes,
		`Unexpected Chapter Five body version or byte count (${bodyBytes}) at point ${point}.`,
	);
	const timings = [decodeMs.total, decodeMs.parse, decodeMs.authored, decodeMs.projection];
	check(
		timings.every((ms) => ms !== undefined && Number.isFinite(ms) && ms >= 0),
		'Missing decode measurements.',
	);
	return {
		catalog: {
			point,
			items: catalog.result.items.length,
			readMs: catalog.result.readMs,
			invokeMs: catalog.invokeMs,
		},
		body: {
			point,
			itemId: bodyRequest.itemId,
			version,
			bytes: bodyBytes,
			readMs: body.result.readMs,
			invokeMs: body.invokeMs,
			...(raw && { receiveMs: raw.receiveMs, unpackMs: raw.unpackMs }),
		},
		decodeMs,
	};
}

async function verifyRawBody(request: Read, observation: ChapterLoadObservation): Promise<void> {
	check(request.kind === 'body' && request.raw && observation.body, 'Missing measured raw body.');
	const { point, itemId, raw } = request;
	const expected = await incrementalNative.body(point, itemId);
	const expectedBytes = encoder.encode(expected.text);
	const actual = observation.body.result;
	check(
		actual.version === expected.version &&
			actual.text === expected.text &&
			raw.bytes.length === expectedBytes.length &&
			raw.bytes.every((byte, index) => byte === expectedBytes[index]),
		`Raw Chapter Five body did not match the JSON oracle at point ${point}.`,
	);
}

function nextFrame(): Promise<void> {
	return new Promise((resolve) => requestAnimationFrame(() => resolve()));
}

async function measure(
	profile: IncrementalLoadProfile,
	transport: Transport,
	openEditor: OpenEditor,
	previewOld: PreviewOld,
) {
	check(Object.hasOwn(workloads, profile), 'Unsupported incremental load benchmark profile.');
	const workload = workloads[profile];
	const reads: Read[] = [];
	const port = recordReads(reads, transport);
	const startupLoad: ChapterLoadObservation = { decodeMs: {} };
	const previewLoad: ChapterLoadObservation = { decodeMs: {} };
	const start = performance.now();
	const editor = await openEditor(port, startupLoad);
	check(editor?.mountTiming, 'The load benchmark editor did not mount with measurements.');
	const { session, view, mountedAt, mountTiming } = editor;
	const active = session.current;
	const state = view.state;
	const workingRevision = session.workingRevision;
	const storedRevision = session.storedRevision;
	const startupReads = reads.length;
	// Give the WebView a frame boundary after mount before measuring a separate user action.
	await nextFrame();
	await nextFrame();
	const preview = await previewOld(previewLoad);

	// Verify after both operations so the document and DOM oracles do not enter the timers.
	check(
		startupReads === 2 && reads.length === 4,
		'Expected one catalog and one body read per phase.',
	);
	const startupRead = reportRead(reads.slice(0, startupReads), activePoint, workload, startupLoad);
	const previewRead = reportRead(reads.slice(startupReads), historicalPoint, workload, previewLoad);
	const activeText = active.doc.textContent;
	const oldText = preview?.doc.textContent;
	check(
		view.dom.isConnected &&
			view.editable &&
			view.dom.querySelector('a[href="#research-1"]') &&
			state.doc === active.doc &&
			active.doc.childCount === 1 &&
			active.point === activePoint &&
			active.note === undefined &&
			activeText.endsWith(activeEnding) &&
			!activeText.includes(historicalEnding),
		'Startup did not mount the active unpaginated Chapter Five with its seed text and link.',
	);
	const outlineRows = document.querySelectorAll('section[aria-label="Working project outline"] li');
	check(
		outlineRows.length === workload.items,
		`Unexpected outline DOM row count: ${outlineRows.length}.`,
	);
	const previewText = document.querySelector(
		'section[aria-label="Read-only inspection"] pre:not([aria-live])',
	)?.textContent;
	check(
		preview?.point === historicalPoint &&
			!preview.doc.eq(active.doc) &&
			oldText?.endsWith(historicalEnding) &&
			!oldText.includes(activeEnding) &&
			previewText?.endsWith(historicalEnding),
		'Preview did not render the older Chapter Five with its seed marker text.',
	);
	const after = session.current;
	check(
		view.state === state &&
			after.doc === active.doc &&
			after.point === active.point &&
			after.parentId === active.parentId &&
			after.note === active.note &&
			session.workingRevision === workingRevision &&
			session.storedRevision === storedRevision &&
			session.storedPoint === activePoint,
		'Preview changed the active editor or draft.',
	);
	// Oracle reads bypass the measured port and never feed the editor or preview.
	if (transport === 'raw') {
		await verifyRawBody(reads[1], startupLoad);
		await verifyRawBody(reads[startupReads + 1], previewLoad);
	}
	return {
		profile,
		transport,
		startup: {
			...startupRead,
			...mountTiming,
			readyMs: mountedAt - start,
			outlineRows: outlineRows.length,
		},
		preview: {
			...previewRead,
			readAndDecodeInclusiveMs: preview.readMs,
			previewTextAndDomFlushInclusiveMs: preview.previewTextAndDomFlushInclusiveMs,
		},
	};
}

export async function runIncrementalLoadBenchmark(
	profile: IncrementalLoadProfile,
	openEditor: OpenEditor,
	previewOld: PreviewOld,
): Promise<void> {
	let error: string | null = null;
	let measurements: string | null = null;
	try {
		const transport = window.__WIDE_INCREMENTAL_LOAD_RAW__ === true ? 'raw' : 'json';
		const report = await measure(profile, transport, openEditor, previewOld);
		const json = JSON.stringify(report);
		check(
			encoder.encode(json).length <= 4096,
			'Load benchmark measurements exceeded the finish_smoke byte limit.',
		);
		measurements = json;
	} catch (cause) {
		error = String(cause);
	}
	await invoke('finish_smoke', { error, measurements });
}
