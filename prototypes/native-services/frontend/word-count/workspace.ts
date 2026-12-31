import { mount, tick, unmount } from 'svelte';
import LocalProjectWorkspace from '../../../../src/lib/editor/local-project/LocalProjectWorkspace.svelte';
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

export function mountWorkspace(
	target: HTMLElement,
	session: string,
	send: WriterTransport,
	upload: Send,
	results?: {
		send: Control;
		render: (totals: Totals) => void;
		shown?: (mode: Mode, total: number) => void;
		holdRecording?: (flush: () => void) => boolean;
	},
) {
	const project = createWriter(session, send);
	project.writer.holdRecording = results?.holdRecording;
	const display = results
		? createDisplay(session, project.opening, results.send, results.render, results.shown)
		: undefined;
	const component = mount(LocalProjectWorkspace, {
		target,
		props: {
			fixtureWriter: project.writer,
			outlineSlot: new ProjectOutlineSlot(),
			elementsSlot: new InsertElementsSlot(),
			pagedChapterTrial: true,
			gitUndoTrial: true,
			pagedNeighborTrial: false,
		},
	});
	return {
		display,
		capture: captureEditor(session, project.opening, upload, display),
		loads: project.loads,
		destroy: () => unmount(component),
	};
}

interface BindTransport {
	(fail: (error: unknown) => void): Control;
}

type WorkspacePort = {
	writer: WriterTransport;
	upload: Send;
	enroll: BindTransport;
	display: BindTransport;
};

function click(target: HTMLElement, label: string) {
	const buttons = Array.from(target.querySelectorAll('button'));
	const button = buttons.find((candidate) => candidate.textContent === label);
	check(!!button && !button.disabled);
	button.click();
}

function appendWord(editor: HTMLElement) {
	const text = editor.querySelector('p')?.firstChild;
	check(text instanceof Text && text.data === 'Chapter 42');
	editor.focus();
	document.getSelection()?.collapse(text, text.length);
	// Use the contenteditable input path, not an edit injected into the snapshot.
	check(document.execCommand('insertText', false, ' extra'));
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
	let release: (() => void) | undefined;
	let holding = false;
	let pinned: ReturnType<typeof selection> | undefined;
	const upload: Send = (input) => {
		if (typeof input === 'string' && JSON.parse(input).op === 'pin') {
			pinned = selection();
		}
		return port.upload(input);
	};
	const workspace = mountWorkspace(target, session, port.writer, upload, {
		send: port.display(fail),
		render({ live, recorded }) {
			output.textContent =
				live === undefined && recorded === undefined
					? ''
					: `Live: ${live ?? '–'} · Recorded: ${recorded ?? '–'}`;
		},
		holdRecording(flush) {
			if (holding) {
				release = flush;
			}
			return holding;
		},
		shown(mode, total) {
			const current = selection();
			check(!!pinned && pinned.every((value, i) => current[i] === value));
			pinned = undefined;
			counts.acknowledge(mode, total);
		},
	});
	const { display } = workspace;
	check(!!display);
	try {
		await wait(performance.now() + 60_000, () => ready.promise);
		const enroll = port.enroll(fail);
		const message = raw({ op: 'enroll', session });
		const capture = async (notice: unknown) => {
			await workspace.capture(notice);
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
			check(chapters[0].textContent === (live === 200 ? 'Chapter 42' : 'Chapter 42 extra'));
			return chapters[0];
		}
		const editor = await checkpoint('initial', 200, 200, 1);
		holding = true;
		appendWord(editor);
		await checkpoint('edited', 201, 200, 1);
		check(!!release);
		holding = false;
		release();
		await checkpoint('recorded', 201, 201, 1);
		// Each history move replaces the changed chapter's view, not its cached writer load.
		click(target, 'Undo Revision');
		await checkpoint('undone', 200, 200, 2);
		click(target, 'Redo Revision');
		await checkpoint('redone', 201, 201, 3);
		click(target, 'Close Project');
		await wait(performance.now() + 30_000, () => closed.promise);
		check(display.signal.aborted && !output.textContent);
	} finally {
		observer.disconnect();
		display.stop();
		await workspace.destroy();
	}
}
