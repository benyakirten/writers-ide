import { DOMSerializer } from 'prosemirror-model';
import { tick } from 'svelte';
import { decodeMarkedContent } from '../../../e2e/fixtures/word-processing/layout-marker-model';
import type { BulkUndoSession } from './bulk-undo-session';
import {
	incrementalNative,
	type IncrementalBody,
	type IncrementalCatalog,
	type IncrementalPort,
} from './incremental-protocol';
import { invoke } from './protocol';

const activePoint = 62;
const parentPoint = 61;
const five = 'chapter';
const six = 'chapter-6';
const marker = 'Bulk edit at point 62.';
const expectedReads = [
	[activePoint, five],
	[parentPoint, five],
	[parentPoint, six],
] as const;

type ReadPort = Pick<IncrementalPort, 'catalog' | 'body'>;
interface OpenFixture {
	(port: ReadPort): Promise<BulkUndoSession | undefined>;
}

function check(ok: unknown, message: string): asserts ok {
	if (!ok) {
		throw new Error(message);
	}
}

async function waitFor(test: () => boolean, message: string): Promise<void> {
	const deadline = performance.now() + 5000;
	while (!test()) {
		check(performance.now() < deadline, message);
		await new Promise((resolve) => window.setTimeout(resolve, 25));
	}
	await tick();
}

function click(root: HTMLElement, selector: string): void {
	const button = root.querySelector<HTMLButtonElement>(selector);
	check(button && !button.disabled, `Bulk Undo control is missing or disabled: ${selector}`);
	button.click();
}

function auditReads() {
	const bodyRequests: [point: number, itemId: string][] = [];
	const catalogRequests: (number | null)[] = [];
	let heldCatalog = false;
	let releaseCatalog!: () => void;
	const catalogGate = new Promise<void>((resolve) => {
		releaseCatalog = resolve;
	});
	let heldFive: IncrementalBody | undefined;
	let loadedSix: IncrementalBody | undefined;
	let releaseFive!: () => void;
	const gate = new Promise<void>((resolve) => {
		releaseFive = resolve;
	});
	const port: ReadPort = {
		async catalog(point) {
			catalogRequests.push(point ?? null);
			const catalog = await incrementalNative.catalog(point);
			if (point === parentPoint) {
				heldCatalog = true;
				await catalogGate;
			}
			return catalog;
		},
		async body(point, itemId) {
			bodyRequests.push([point, itemId]);
			const body = await incrementalNative.body(point, itemId);
			if (point === parentPoint && itemId === five) {
				// The native read has finished. Only delivery to the session is held.
				heldFive = body;
				await gate;
			} else if (point === parentPoint && itemId === six) {
				loadedSix = body;
			}
			return body;
		},
	};
	return {
		port,
		bodyRequests,
		catalogRequests,
		releaseCatalog,
		releaseFive,
		get heldCatalog() {
			return heldCatalog;
		},
		get heldFive() {
			return heldFive;
		},
		get loadedSix() {
			return loadedSix;
		},
	};
}

type ReadAudit = ReturnType<typeof auditReads>;

function checkBodyRequests(audit: ReadAudit, count: number): void {
	const expected = expectedReads.slice(0, count);
	const actual = JSON.stringify(audit.bodyRequests);
	check(actual === JSON.stringify(expected), `Unexpected Bulk Undo body requests: ${actual}`);
}

function checkReferences(active: IncrementalCatalog, parent: IncrementalCatalog): number {
	check(active.items.length === 77 && parent.items.length === 77, 'Expected 77 outline items.');
	const beforeById = new Map(parent.items.map((item) => [item.id, item]));
	let changed = 0;
	for (const item of active.items) {
		const before = beforeById.get(item.id);
		check(before?.kind === item.kind, `Missing parent catalog item: ${item.id}`);
		if (item.kind === 'chapter') {
			check(
				item.bodyVersion === activePoint &&
					before.bodyVersion !== null &&
					before.bodyVersion !== item.bodyVersion,
				`Undo did not restore the chapter body reference: ${item.id}`,
			);
			changed++;
		} else {
			check(before.bodyVersion === item.bodyVersion, `Unexpected body change: ${item.id}`);
		}
	}
	check(changed === 72, `Expected 72 changed chapter references, got ${changed}.`);
	return changed;
}

function chapterView(root: HTMLElement, point: number, itemId: string, state: string): HTMLElement {
	const view = root.querySelector<HTMLElement>('#bulk-undo-chapter-view');
	check(
		view?.dataset.point === String(point) &&
			view.dataset.itemId === itemId &&
			view.dataset.state === state,
		`Expected the visible chapter target (${point}, ${itemId}) to be ${state}.`,
	);
	return view;
}

function expectedText(body: IncrementalBody): string | null {
	const doc = decodeMarkedContent(body.text);
	const serializer = DOMSerializer.fromSchema(doc.type.schema);
	return serializer.serializeFragment(doc.content).textContent;
}

function checkChapterSix(root: HTMLElement, body: IncrementalBody): void {
	const shown = chapterView(root, parentPoint, six, 'ready');
	const editor = shown.querySelector('.ProseMirror');
	const text = editor?.textContent;
	check(
		shown.dataset.bodyVersion === String(body.version),
		'The view targets the wrong Chapter Six version.',
	);
	check(
		text && !text.includes(marker) && text === expectedText(body),
		'The view did not show the restored Chapter Six body.',
	);
}

async function checkLoadingIndicator(container: HTMLElement, label: string): Promise<void> {
	function isVisible(): boolean {
		const status = container.querySelector('[role="status"]');
		const spinner = status?.querySelector('.loading-spinner');
		return (
			status?.textContent?.trim() === label &&
			spinner !== null &&
			spinner !== undefined &&
			getComputedStyle(spinner).visibility === 'visible' &&
			spinner.getBoundingClientRect().width > 0
		);
	}
	await waitFor(isVisible, `Loading indicator did not become visible: ${label}`);
	for (let frame = 0; frame < 2; frame++) {
		await new Promise((resolve) => window.requestAnimationFrame(resolve));
	}
	check(isVisible(), `Loading indicator disappeared before delivery: ${label}`);
}

async function exercise(root: HTMLElement, open: OpenFixture, audit: ReadAudit) {
	const session = await open(audit.port);
	check(session, 'Bulk Undo fixture did not open.');
	const { catalog: active, ignoredLoads } = session.current;
	check(
		active.point === activePoint &&
			active.savedPoint === activePoint &&
			active.revision === activePoint &&
			active.parent === parentPoint,
		'Unexpected initial Bulk Undo point, parent or revision.',
	);
	const initial = chapterView(root, activePoint, five, 'ready');
	const editor = initial.querySelector('.ProseMirror[contenteditable="false"]');
	const paragraphs = Array.from(editor?.querySelectorAll('p') ?? []);
	check(
		paragraphs.some((paragraph) => paragraph.textContent === marker),
		'The read-only Chapter Five did not show the bulk edit paragraph.',
	);
	check(root.querySelectorAll('#outline li').length === 77, 'The outline did not render 77 items.');
	check(
		root.querySelectorAll('#outline button').length === 72,
		'The outline did not render 72 chapter controls.',
	);
	checkBodyRequests(audit, 1);

	click(root, '#bulk-undo');
	await checkLoadingIndicator(root, 'Reading the parent outline…');
	await waitFor(() => audit.heldCatalog, 'The parent catalog did not reach the delivery gate.');
	const stillActive = chapterView(root, activePoint, five, 'ready');
	check(
		stillActive.textContent?.includes(marker),
		'The active chapter disappeared before the catalog arrived.',
	);
	checkBodyRequests(audit, 1);
	audit.releaseCatalog();
	await waitFor(
		() => audit.heldFive !== undefined,
		'The parent Chapter Five read did not reach the delivery gate.',
	);
	const { catalog: parent } = session.current;
	check(
		parent.point === parentPoint && parent.savedPoint === activePoint,
		'Undo did not select the parent in memory.',
	);
	const changedChapterVersions = checkReferences(active, parent);
	const loading = chapterView(root, parentPoint, five, 'loading');
	check(
		!loading.querySelector('.ProseMirror') && !loading.textContent?.includes(marker),
		'Stale text remained visible while the parent Chapter Five was loading.',
	);
	const held = audit.heldFive;
	check(
		held && loading.dataset.bodyVersion === String(held.version),
		'The view targets the wrong parent Chapter Five version.',
	);
	check(
		!held.text.includes(marker),
		'The parent Chapter Five response still contains the bulk edit.',
	);
	checkBodyRequests(audit, 2);
	await checkLoadingIndicator(loading, 'Loading Chapter Five…');

	click(root, `#outline [data-item-id="${six}"] button`);
	await waitFor(
		() => session.current.view.kind === 'ready' && session.current.view.target.itemId === six,
		'Restored Chapter Six did not become ready while Chapter Five was held.',
	);
	const body = audit.loadedSix;
	check(body, 'Missing Chapter Six body response.');
	checkChapterSix(root, body);
	audit.releaseFive();
	await waitFor(
		() => session.current.ignoredLoads > ignoredLoads,
		'The late Chapter Five response was not ignored.',
	);
	check(
		session.current.ignoredLoads === ignoredLoads + 1,
		'Expected exactly one ignored body response.',
	);
	checkChapterSix(root, body);
	check(
		!root.querySelector('.loading-spinner'),
		'A loading indicator survived the chapter switch.',
	);
	checkBodyRequests(audit, 3);

	// This read verifies the saved head without entering the session's request audit.
	const saved = await incrementalNative.catalog();
	check(
		saved.point === activePoint &&
			saved.savedPoint === activePoint &&
			saved.revision === activePoint,
		'Bulk Undo changed the saved head.',
	);
	checkBodyRequests(audit, 3);
	check(
		JSON.stringify(audit.catalogRequests) === JSON.stringify([null, parentPoint]),
		'Unexpected Bulk Undo catalog requests.',
	);
	return {
		changedChapterVersions,
		loadingIndicators: ['outline', 'chapter'],
		bodyRequests: audit.bodyRequests,
		catalogRequests: audit.catalogRequests,
		ignoredLoads: session.current.ignoredLoads,
		workingPoint: session.current.catalog.point,
		savedPoint: saved.point,
	};
}

export async function runBulkUndoSmoke(root: HTMLElement, open: OpenFixture): Promise<void> {
	const audit = auditReads();
	let error: string | null = null;
	let measurements: string | null = null;
	try {
		measurements = JSON.stringify(await exercise(root, open, audit));
		check(
			new TextEncoder().encode(measurements).length <= 4096,
			'Bulk Undo smoke report is too large.',
		);
	} catch (cause) {
		error = String(cause);
		measurements = null;
	} finally {
		audit.releaseCatalog();
		audit.releaseFive();
	}
	await invoke('finish_smoke', { error, measurements });
}
