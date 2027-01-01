import { mount, tick, unmount } from 'svelte';
import LocalProjectWorkspace from '../../../../src/lib/editor/local-project/LocalProjectWorkspace.svelte';
import ProjectOutline from '../../../../src/lib/editor/local-project/outline/ProjectOutline.svelte';
import ProjectOutlineToolbar from '../../../../src/lib/editor/local-project/outline/ProjectOutlineToolbar.svelte';
import { ProjectOutlineSlot } from '../../../../src/lib/editor/local-project/outline/project-outline.svelte';
import { InsertElementsSlot } from '../../../../src/lib/editor/local-project/insert-elements/insert-elements.svelte';
import { createWriter, type WriterTransport } from './writer';
import { captureEditor } from './editor';
import { createDisplay, type Totals } from './display';
import type { Control } from './control';
import type { Send } from '../capture/upload';
import { ack } from '../../../../src/lib/plugins/native/replies';
import { check, raw, wait, type Mode } from '../capture/wire';
import { countCheckpoints } from './checkpoints';
import type { editorTrial } from './trial-display';

export function mountWorkspace(
	target: HTMLElement,
	session: string,
	send: WriterTransport,
	upload: Send,
	results?: {
		send: Control;
		measurement?: ReturnType<typeof editorTrial>;
		render: (totals: Totals) => void;
		shown?: (mode: Mode, total: number) => void;
	},
	holdRecording?: (flush: () => void) => boolean,
) {
	const project = createWriter(session, send);
	project.writer.holdRecording = holdRecording;
	const display = results
		? createDisplay(
				session,
				project.opening,
				results.send,
				results.render,
				results.shown,
				results.measurement,
			)
		: undefined;
	const outlineSlot = new ProjectOutlineSlot();
	const component = mount(LocalProjectWorkspace, {
		target,
		props: {
			fixtureWriter: project.writer,
			outlineSlot,
			elementsSlot: new InsertElementsSlot(),
			pagedChapterTrial: true,
			gitUndoTrial: true,
			pagedNeighborTrial: false,
		},
	});
	return {
		display,
		outlineSlot,
		capture: captureEditor(session, project.opening, upload, display),
		loads: project.loads,
		destroy: () => unmount(component),
	};
}

interface BindTransport {
	(fail: (error: unknown) => void): Control;
}

export type WorkspacePort = {
	writer: WriterTransport;
	upload: Send;
	enroll: BindTransport;
	display: BindTransport;
};

export function click(target: HTMLElement, label: string) {
	const buttons = Array.from(target.querySelectorAll('button'));
	const button = buttons.find((candidate) => candidate.textContent === label);
	check(!!button && !button.disabled);
	button.click();
}

export const texts = ['Chapter 42', 'Chapter 42 extra', 'Chapter 42 extra again'];

// The same two writer actions run with and without analysis in the browser check.
export function scriptedEdits(send: WriterTransport) {
	const firstReply = Promise.withResolvers<void>();
	const apply = Promise.withResolvers<void>();
	let records = 0;
	let holding = false;
	let flush: (() => void) | undefined;
	let accepted: (() => void) | undefined;

	const writer: WriterTransport = async (message) => {
		const reply = await send(message);
		if (JSON.parse(message).op === 'record') {
			records++;
			if (records === 1) {
				// Rust has settled the write. Only delivery to this test editor is delayed.
				firstReply.resolve();
				await apply.promise;
			}
		}
		return reply;
	};
	function holdRecording(callback: () => void) {
		if (holding) {
			flush = callback;
			accepted?.();
		}
		return holding;
	}
	async function append(editor: HTMLElement, index: 0 | 1) {
		const text = editor.querySelector('p')?.firstChild;
		check(text instanceof Text && text.data === texts[index]);
		editor.focus();
		document.getSelection()?.collapse(text, text.length);
		const scheduled = Promise.withResolvers<void>();
		accepted = scheduled.resolve;
		holding = true;
		// Use the contenteditable input path, not an edit injected into the snapshot.
		check(document.execCommand('insertText', false, index === 0 ? ' extra' : ' again'));
		await wait(performance.now() + 10_000, () => scheduled.promise);
		accepted = undefined;
		check(editor.textContent === texts[index + 1]);
	}
	function record() {
		check(holding && !!flush);
		holding = false;
		const run = flush;
		flush = undefined;
		run();
	}
	async function startFirst(signal?: AbortSignal) {
		record();
		await wait(performance.now() + 30_000, () => firstReply.promise, signal);
	}
	return { writer, holdRecording, append, startFirst, applyFirst: apply.resolve, record };
}

function selection() {
	const current = document.getSelection();
	return [current?.anchorNode, current?.anchorOffset, current?.focusNode, current?.focusOffset];
}

export async function incrementalWorkspace(
	target: HTMLElement,
	output: HTMLElement,
	session: string,
	port: WorkspacePort,
) {
	const counts = countCheckpoints();
	const ready = Promise.withResolvers<void>();
	const closed = Promise.withResolvers<void>();
	const selector = '[aria-label="Paged chapter"]';
	const mounted = new Set<Element>();
	const observer = new MutationObserver(() => {
		for (const chapter of target.querySelectorAll(selector)) {
			mounted.add(chapter);
			ready.resolve();
		}
		if (mounted.size && target.querySelector('[role="status"]')?.textContent === 'Fixture closed') {
			closed.resolve();
		}
	});
	observer.observe(target, { subtree: true, childList: true, characterData: true });
	function fail(error: unknown) {
		workspace.display?.stop(error);
	}
	const edits = scriptedEdits(port.writer);
	const queued = Promise.withResolvers<void>();
	let overlapping = false;
	let pinned: ReturnType<typeof selection> | undefined;
	const upload: Send = (input) => {
		if (typeof input === 'string' && JSON.parse(input).op === 'pin') {
			pinned = selection();
		}
		return port.upload(input);
	};
	const workspace = mountWorkspace(
		target,
		session,
		edits.writer,
		upload,
		{
			send: port.display(fail),
			render({ live, recorded }) {
				output.textContent =
					live === undefined && recorded === undefined
						? ''
						: `Live: ${live ?? '–'} · Recorded: ${recorded ?? '–'}`;
			},
			shown(mode, total) {
				const current = selection();
				check(!!pinned && pinned.every((value, i) => current[i] === value));
				pinned = undefined;
				counts.acknowledge(mode, total);
			},
		},
		edits.holdRecording,
	);
	const { display, outlineSlot } = workspace;
	check(!!display);
	const unregister = outlineSlot.register(ProjectOutline);
	const toolbar = mount(ProjectOutlineToolbar, { target, props: { slot: outlineSlot } });
	try {
		await wait(performance.now() + 60_000, () => ready.promise);
		const enroll = port.enroll(fail);
		const message = raw({ op: 'enroll', session });
		const capture = async (notice: unknown) => {
			const pending = workspace.capture(notice);
			if (overlapping) {
				queued.resolve();
			}
			await pending;
		};
		ack(await wait(performance.now() + 2000, () => enroll(message, capture)));
		await display.bind();
		const signal = display.signal;
		async function checkpoint(
			name: Parameters<typeof counts.through>[0],
			live: number,
			recorded: number,
			mounts: number,
		) {
			await counts.through(name, signal);
			await tick();
			check(output.textContent === `Live: ${live} · Recorded: ${recorded}`);
			const chapters = target.querySelectorAll<HTMLElement>(selector);
			check(mounted.size === mounts && chapters.length === 1 && workspace.loads() === 1);
			const expected = name === 'added' ? '' : texts[live - 200];
			check(chapters[0].textContent === expected);
			return chapters[0];
		}
		const editor = await checkpoint('initial', 200, 200, 1);
		await edits.append(editor, 0);
		await checkpoint('edited', 201, 200, 1);
		await edits.startFirst(signal);
		check(output.textContent === 'Live: 201 · Recorded: –');
		overlapping = true;
		await edits.append(editor, 1);
		// Enqueue the live request behind the unresolved writer turn. Waiting for
		// its pin or its result here would deadlock the fixture.
		await wait(performance.now() + 10_000, () => queued.promise, signal);
		check(!output.textContent && !pinned);
		overlapping = false;
		edits.applyFirst();
		await checkpoint('firstRecord', 202, 201, 1);
		edits.record();
		await checkpoint('recorded', 202, 202, 1);
		// Each history move replaces the changed chapter's view, not its cached writer load.
		click(target, 'Undo Revision');
		await checkpoint('undone', 201, 201, 2);
		click(target, 'Redo Revision');
		await checkpoint('redone', 202, 202, 3);
		const original = outlineSlot.props?.currentId;
		check(!!original && outlineSlot.props?.chapters[41].id === original);
		click(target, 'Rename Chapter');
		await tick();
		const input = target.querySelector<HTMLInputElement>('form input[required]');
		check(!!input && input.value === 'Chapter 42');
		input.value = 'Revised chapter';
		input.dispatchEvent(new Event('input', { bubbles: true }));
		await tick();
		click(target, 'Apply Name');
		await checkpoint('renamed', 202, 202, 3);
		check(outlineSlot.props?.chapters[41].title === 'Revised chapter');
		click(target, 'Move Down');
		await checkpoint('moved', 202, 202, 4);
		check(outlineSlot.props?.chapters[42].id === original);
		click(target, 'Add Chapter');
		await checkpoint('added', 202, 202, 5);
		const added = outlineSlot.props?.chapters[43];
		check(added?.title === 'Chapter 101' && outlineSlot.props?.currentId === added.id);
		click(target, 'Undo Revision');
		await checkpoint('undoAdd', 202, 202, 6);
		check(outlineSlot.props?.chapters.length === 100 && outlineSlot.props.currentId === original);
		click(target, 'Redo Revision');
		await checkpoint('redoAdd', 202, 202, 6);
		check(
			outlineSlot.props?.chapters[43].id === added.id && outlineSlot.props.currentId === original,
		);
		click(target, 'Close Project');
		await wait(performance.now() + 30_000, () => closed.promise);
		check(display.signal.aborted && !output.textContent);
	} finally {
		edits.applyFirst();
		observer.disconnect();
		display.stop();
		await unmount(toolbar);
		unregister();
		await workspace.destroy();
	}
}
