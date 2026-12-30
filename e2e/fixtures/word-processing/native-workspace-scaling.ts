import { invoke } from '@tauri-apps/api/core';
import { tick } from 'svelte';
import type { Node } from 'prosemirror-model';
import { TextSelection } from 'prosemirror-state';
import type { EditorView } from 'prosemirror-view';
import type { CommitHistorySnapshot } from '$lib/editor/local-project/revision-history/commit-history';
import { decodeChapter } from '$lib/editor/local-project/document';
import { projectLayoutParagraphSelection } from './authored-project-history';

export type ScalingMetrics = {
	invokeMs?: number;
	nativeMs?: number;
	applySnapshotMs?: number;
	inspectMs?: number;
	inspectNativeMs?: number;
	confirmMs?: number;
	confirmNativeMs?: number;
	stageMs?: number;
	prefixPages?: number;
	reflowMs: number;
	longestStepMs?: number;
	paginationSteps: number;
	capReached: boolean;
};

type Phase = ScalingMetrics & {
	action: string;
	actionMs: number;
	frameGapMs: number;
	destinationVisible?: boolean;
	targetPages?: number;
};
export type ViewportTailReport = {
	status: 'completed' | 'cancelled' | 'failed';
	elapsedMs: number;
	from: number;
	steps: number;
	longestStepMs: number;
	error?: string;
};
type ViewportRestartReport = {
	superseded: ViewportTailReport;
	finished: ViewportTailReport;
	pages: number;
};
type ViewportSwitchReport = {
	completed: ViewportTailReport;
	afterEdit: ViewportTailReport;
	restarted?: ViewportRestartReport;
};

type Workspace = {
	viewport: HTMLElement;
	open(): Promise<void>;
	record(): Promise<void>;
	visit(id: string): Promise<void>;
	jump(id: string): void;
	view(): EditorView;
	read(): CommitHistorySnapshot & {
		snapshot: { outline: { id: string; title: string }[]; documents: string[] };
	};
	verify(documents: string[], allowRefusal?: boolean): void;
	readAuthored(doc: Node): Node;
	verifyGraph(history: CommitHistorySnapshot): Promise<void>;
	tail(): Promise<ViewportTailReport> | undefined;
	fault(): string;
};

function nextFrame(): Promise<number> {
	return new Promise((resolve) => requestAnimationFrame(resolve));
}

export class ProgressProbe {
	metrics?: ScalingMetrics;
	readonly phases: Phase[] = [];

	async measure(action: string, run: () => void | Promise<void>): Promise<Phase> {
		const metrics = { reflowMs: 0, paginationSteps: 0, capReached: false };
		let previous = await nextFrame();
		let frameGapMs = 0;
		let handle: number;
		const sample = (now: number): void => {
			frameGapMs = Math.max(frameGapMs, now - previous);
			previous = now;
			handle = requestAnimationFrame(sample);
		};
		handle = requestAnimationFrame(sample);
		this.metrics = metrics;
		const start = performance.now();
		try {
			await run();
			await tick();
			const actionMs = performance.now() - start;
			await nextFrame();
			await nextFrame();
			const phase = { action, actionMs, frameGapMs, ...metrics };
			this.phases.push(phase);
			return phase;
		} finally {
			cancelAnimationFrame(handle);
			this.metrics = undefined;
		}
	}
}

const firstTail = 'After the explicit break in Chapter 1.';

function selectParagraphStart(doc: Node, text: string): TextSelection {
	let position: number | undefined;
	doc.descendants((node, offset) => {
		if (node.isTextblock && node.textContent.startsWith(text)) {
			position = offset + 1;
		}
		return position === undefined;
	});
	if (position === undefined) {
		throw new Error('Cannot find the expected benchmark paragraph.');
	}
	return TextSelection.create(doc, position);
}

function selectAfterFirstBreak(view: EditorView): void {
	const selection = selectParagraphStart(view.state.doc, firstTail);
	const pageIndex = selection.$from.index(0);
	const previousPage = pageIndex > 0 ? view.state.doc.child(pageIndex - 1) : null;
	if (previousPage?.lastChild?.type.name !== 'pageEnd' || selection.$from.index(1) !== 0) {
		throw new Error('The explicit break did not put the following paragraph on the next page.');
	}
	view.dispatch(view.state.tr.setSelection(selection));
}

function insertBenchmarkText(view: EditorView, text: string): void {
	view.dom.dispatchEvent(
		new InputEvent('beforeinput', {
			data: text,
			inputType: 'insertText',
			bubbles: true,
			cancelable: true,
		}),
	);
}

function typePrefix(view: EditorView, text: string): void {
	insertBenchmarkText(view, text);
	if (!view.state.selection.$from.parent.textContent.startsWith(`${text}${firstTail}`)) {
		throw new Error('Synthetic input did not insert the expected text.');
	}
}

function withPrefix(documents: string[], text: string): string[] {
	return documents.map((body, index) =>
		index === 0 ? body.replace(firstTail, `${text}${firstTail}`) : body,
	);
}

function verifyJump(workspace: Workspace, view: EditorView, title: string): boolean {
	const { from, $from } = view.state.selection;
	if (workspace.view() !== view || $from.parent.textContent !== title) {
		throw new Error(`The outline did not select ${title} in the same editor.`);
	}
	const caret = view.coordsAtPos(from);
	const bounds = workspace.viewport.getBoundingClientRect();
	return caret.top >= bounds.top && caret.bottom <= bounds.bottom;
}

async function exercise(workspace: Workspace, probe: ProgressProbe): Promise<void> {
	const baseline = workspace.read();
	const original = baseline.snapshot.documents;
	workspace.verify(original);
	const view = workspace.view();
	selectAfterFirstBreak(view);
	await probe.measure('type', () => typePrefix(view, 'B '));
	const branchB = withPrefix(original, 'B ');
	workspace.verify(branchB);

	workspace.viewport.scrollTop = 0;
	await probe.measure('scroll', () => {
		const { viewport } = workspace;
		viewport.scrollTop += Math.round(viewport.clientHeight / 2);
	});
	if (workspace.viewport.scrollTop <= 0) {
		throw new Error('The manuscript viewport did not scroll.');
	}
	const destination = baseline.snapshot.outline.at(-1)!;
	const jump = await probe.measure('outline-jump', () => workspace.jump(destination.id));
	jump.destinationVisible = verifyJump(workspace, view, destination.title);

	await probe.measure('record', workspace.record);
	const b = workspace.read();
	if (b.active === baseline.active || b.revisions.length !== 2) {
		throw new Error('Recording did not create revision B.');
	}
	workspace.verify(branchB);
	await workspace.visit(baseline.active);
	workspace.verify(original);
	const alternateView = workspace.view();
	selectAfterFirstBreak(alternateView);
	typePrefix(alternateView, 'C ');
	await workspace.record();
	const c = workspace.read();
	const parentOf = (id: string) => c.revisions.find((revision) => revision.id === id)?.parent;
	if (
		c.active === b.active ||
		c.revisions.length !== 3 ||
		parentOf(c.active) !== baseline.active ||
		parentOf(b.active) !== baseline.active
	) {
		throw new Error('Expected two alternative revisions from the same base.');
	}
	workspace.verify(withPrefix(original, 'C '));
	await probe.measure('switch-branch', () => workspace.visit(b.active));
	if (workspace.read().active !== b.active) {
		throw new Error('The graph did not switch back to revision B.');
	}
	workspace.verify(branchB);
}

async function exerciseRecord(workspace: Workspace, probe: ProgressProbe): Promise<void> {
	const baseline = workspace.read();
	const view = workspace.view();
	workspace.verify(baseline.snapshot.documents);
	selectAfterFirstBreak(view);
	typePrefix(view, 'B ');
	const expected = withPrefix(baseline.snapshot.documents, 'B ');
	workspace.verify(expected);
	const recording = await probe.measure('record', workspace.record);
	const result = workspace.read();
	if (workspace.view() !== view || !view.editable) {
		throw new Error('Record did not unlock the original editor.');
	}
	if (recording.capReached) {
		if (
			result.active !== baseline.active ||
			result.revisions.length !== baseline.revisions.length
		) {
			throw new Error('A capped Record wrote a revision.');
		}
		return;
	}
	workspace.verify(expected);
	const revision = result.revisions.find(({ id }) => id === result.active);
	if (
		result.saved !== baseline.saved ||
		revision?.parent !== baseline.active ||
		result.revisions.length !== baseline.revisions.length + 1 ||
		!Number.isFinite(recording.nativeMs) ||
		recording.paginationSteps === 0
	) {
		throw new Error('Record did not retain the expected revision.');
	}
	const documents = result.snapshot.documents;
	if (
		documents.length !== expected.length ||
		!documents.every((body, index) => decodeChapter(body).eq(decodeChapter(expected[index])))
	) {
		throw new Error('The revision receipt did not contain the exact edited draft.');
	}
}

async function exerciseStagedSwitch(
	workspace: Workspace,
	probe: ProgressProbe,
	viewportFirst: boolean,
	restartAfterEdit: boolean,
): Promise<ViewportSwitchReport | undefined> {
	const baseline = workspace.read();
	const b = baseline.revisions.find(({ id }) => id === baseline.active);
	const c = baseline.revisions.find(({ title }) => title === 'Generated branch C');
	const original = baseline.snapshot.documents;
	if (
		!b ||
		!c ||
		b.title !== 'Generated branch B' ||
		!b.parent ||
		b.parent !== c.parent ||
		b.id !== baseline.saved ||
		c.id === b.id ||
		!original[0].includes(`B ${firstTail}`)
	) {
		throw new Error('Expected saved B and a retained sibling C in the switch benchmark.');
	}
	const oldView = workspace.view();
	const switching = await probe.measure('switch-branch', () => workspace.visit(c.id));
	const next = workspace.read();
	const view = workspace.view();
	const capped = switching.capReached;
	const target = capped ? b.id : c.id;
	const confirmed = Number.isFinite(switching.confirmNativeMs);
	if (
		!view.editable ||
		next.active !== target ||
		next.saved !== b.id ||
		(view === oldView) !== capped ||
		!Number.isFinite(switching.inspectNativeMs) ||
		confirmed === capped
	) {
		throw new Error('The staged switch did not leave the expected verified revision editable.');
	}
	const expected = capped
		? original
		: [original[0].replace(`B ${firstTail}`, `C ${firstTail}`), ...original.slice(1)];
	workspace.verify(expected, capped);
	await workspace.verifyGraph(next);
	const status = await invoke<CommitHistorySnapshot>('manuscript_history_trial', {
		request: { kind: 'status' },
	});
	if (status.active !== target || status.saved !== b.id) {
		throw new Error('The native current or saved revision disagreed with the editor.');
	}
	if (!viewportFirst) {
		if (!capped) {
			switching.targetPages = view.state.doc.childCount;
		}
		return;
	}
	const completed = await workspace.tail();
	if (
		capped ||
		!switching.prefixPages ||
		!completed ||
		completed.status !== 'completed' ||
		view.state.doc.childCount !== switching.prefixPages + completed.steps
	) {
		throw new Error(
			completed?.error ?? 'The first viewport or the remaining pages did not complete.',
		);
	}
	switching.targetPages = view.state.doc.childCount;
	workspace.verify(expected);
	if (restartAfterEdit) {
		const result = await verifyTailRestart(
			workspace,
			b.id,
			original,
			switching.prefixPages,
			switching.targetPages,
		);
		return { completed, ...result };
	}
	const afterEdit = await verifyTailCancellation(workspace, b.id, original);
	return { completed, afterEdit };
}

async function verifyTailCancellation(
	workspace: Workspace,
	saved: string,
	documents: string[],
): Promise<ViewportTailReport> {
	await workspace.visit(saved);
	const view = workspace.view();
	const scheduled = workspace.tail();
	if (!scheduled || !view.editable || workspace.read().active !== saved) {
		throw new Error('Returning to B did not leave an editable viewport with pending layout.');
	}
	const start = TextSelection.atStart(view.state.doc);
	view.dispatch(view.state.tr.setSelection(start));
	insertBenchmarkText(view, 'Edit ');
	const edited = view.state.doc;
	const report = await scheduled;
	await nextFrame();
	await nextFrame();
	if (report.status !== 'cancelled' || view.state.doc !== edited) {
		throw new Error('The first edit did not stop the remaining layout.');
	}
	workspace.verify([documents[0].replace('Chapter 1', 'Edit Chapter 1'), ...documents.slice(1)]);
	return report;
}

async function verifyTailRestart(
	workspace: Workspace,
	saved: string,
	documents: string[],
	prefix: number,
	baselinePages: number,
): Promise<{ afterEdit: ViewportTailReport; restarted: ViewportRestartReport }> {
	await workspace.visit(saved);
	const view = workspace.view();
	const initial = workspace.tail();
	if (!initial || !view.editable || workspace.read().active !== saved) {
		throw new Error('Expected editable B with an unfinished viewport pass.');
	}
	const selection = selectParagraphStart(view.state.doc, `B ${firstTail}`);
	const dirtyFrom = Math.min(prefix, Math.max(0, selection.$from.index(0) - 1));
	view.dispatch(view.state.tr.setSelection(selection));
	const firstEdit = 'New paragraph text spans the page. '.repeat(22);
	const secondEdit = 'Second edit. ';
	insertBenchmarkText(view, firstEdit);
	await Promise.resolve();
	const firstReplacement = workspace.tail();
	insertBenchmarkText(view, secondEdit);
	await Promise.resolve();
	const lastReplacement = workspace.tail();
	if (
		!firstReplacement ||
		firstReplacement === initial ||
		!lastReplacement ||
		lastReplacement === firstReplacement ||
		lastReplacement === initial
	) {
		throw new Error('The edits did not schedule distinct replacement passes.');
	}
	const [afterEdit, superseded, finished] = await Promise.all([
		initial,
		firstReplacement,
		lastReplacement,
	]);
	if (
		afterEdit.status !== 'cancelled' ||
		superseded.status !== 'cancelled' ||
		finished.status !== 'completed' ||
		finished.from !== dirtyFrom
	) {
		throw new Error(
			finished.error ?? 'The revised draft did not resume at its first invalid page.',
		);
	}
	const inserted = firstEdit + secondEdit;
	const editedParagraph = `${inserted}B ${firstTail}`;
	const expected = documents[0].replace(`B ${firstTail}`, editedParagraph);
	workspace.verify([expected, ...documents.slice(1)]);
	const { doc, selection: caret } = view.state;
	if (doc.childCount <= baselinePages) {
		throw new Error(`The wrapping edit did not add pages (${baselinePages} → ${doc.childCount}).`);
	}
	if (!(caret instanceof TextSelection) || !caret.empty) {
		throw new Error('The wrapping edit did not leave a collapsed model caret.');
	}
	// Layout can split the second insertion between pages. Verify the caret in the authored
	// paragraph, where continuation boundaries do not introduce extra characters.
	const authored = workspace.readAuthored(doc);
	const paragraphStart = selectParagraphStart(authored, editedParagraph);
	const expectedOffset = paragraphStart.from + inserted.length;
	const authoredCaret = projectLayoutParagraphSelection(authored, doc, caret);
	if (authoredCaret.from !== expectedOffset) {
		throw new Error(
			`The wrapping edit moved the authored caret (${expectedOffset} → ${authoredCaret.from}).`,
		);
	}
	return { afterEdit, restarted: { superseded, finished, pages: doc.childCount } };
}

export async function runWorkspaceScaling(
	chapters: number,
	workspace: Workspace,
	probe: ProgressProbe,
	cooperativeOpen = false,
	recordMode?: 'sync' | 'cooperative',
	stagedSwitch?: 'sync' | 'cooperative' | 'viewport' | 'viewport-restart',
): Promise<void> {
	const mode =
		stagedSwitch === 'viewport-restart'
			? 'viewport-restart-'
			: stagedSwitch === 'viewport'
				? 'viewport-switch-'
				: stagedSwitch
					? `staged-switch-${stagedSwitch === 'cooperative' ? 'cooperative-' : ''}`
					: recordMode
						? `record-${recordMode}-`
						: cooperativeOpen
							? 'cooperative-'
							: '';
	const strategy = `git-workspace-scale-${mode}${chapters}`;
	let corpus;
	let viewportSwitch: ViewportSwitchReport | undefined;
	let error: string | undefined;
	try {
		const opening = await probe.measure('open', workspace.open);
		const { snapshot } = workspace.read();
		const view = workspace.view();
		if (
			snapshot.documents.length !== chapters ||
			snapshot.outline.length !== chapters ||
			!Number.isFinite(opening.nativeMs)
		) {
			throw new Error('Expected the generated native scaling workload.');
		}
		const encoder = new TextEncoder();
		const bytes = snapshot.documents.map((body) => encoder.encode(body).byteLength);
		const page = view.dom.querySelector('.prosemirror-page')?.getBoundingClientRect();
		corpus = {
			bodyBytes: bytes.reduce((total, size) => total + size, 0),
			pagesAfterOpen: view.state.doc.childCount,
			editorElementsAfterOpen: view.dom.querySelectorAll('*').length,
			pageWidth: page?.width,
			pageHeight: page?.height,
			viewportWidth: workspace.viewport.clientWidth,
			viewportHeight: workspace.viewport.clientHeight,
		};
		if (!opening.capReached) {
			if (cooperativeOpen) {
				workspace.verify(snapshot.documents);
				if (!view.editable || !Number.isFinite(opening.longestStepMs)) {
					throw new Error('Cooperative open did not verify and unlock the editor.');
				}
				if (stagedSwitch) {
					viewportSwitch = await exerciseStagedSwitch(
						workspace,
						probe,
						stagedSwitch === 'viewport' || stagedSwitch === 'viewport-restart',
						stagedSwitch === 'viewport-restart',
					);
				} else if (recordMode) {
					await exerciseRecord(workspace, probe);
				}
			} else {
				await exercise(workspace, probe);
			}
		}
	} catch (failure) {
		error = workspace.fault() || String(failure);
	}
	const capped = probe.phases.find((phase) => phase.capReached);
	await invoke('manuscript_benchmark_finish', {
		report: {
			strategy,
			chapters,
			cooperativeOpen,
			recordMode,
			stagedSwitch,
			viewportSwitch,
			corpus,
			phases: probe.phases,
			cappedAt: capped?.action,
			...(error && (!capped || recordMode || stagedSwitch) && { error }),
		},
	});
}
