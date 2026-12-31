import { mount, unmount } from 'svelte';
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
import { initialCounts } from './initial';

export function mountWorkspace(
	target: HTMLElement,
	session: string,
	send: WriterTransport,
	upload: Send,
	results?: {
		send: Control;
		render: (totals: Totals) => void;
		shown?: (mode: Mode, total: number) => void;
	},
) {
	const project = createWriter(session, send);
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

export async function initialWorkspace(
	target: HTMLElement,
	output: HTMLElement,
	session: string,
	port: WorkspacePort,
) {
	const initial = initialCounts();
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
	const workspace = mountWorkspace(target, session, port.writer, port.upload, {
		send: port.display(fail),
		render({ live, recorded }) {
			output.textContent =
				live === undefined && recorded === undefined
					? ''
					: `Live: ${live ?? '–'} · Recorded: ${recorded ?? '–'}`;
		},
		shown: initial.acknowledge,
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
		await initial.wait(display.signal);
		check(output.textContent === 'Live: 200 · Recorded: 200');
		const chapters = target.querySelectorAll(selector);
		check(mounted.size === 1 && chapters.length === 1 && workspace.loads() === 1);
		check(chapters[0].textContent === 'Chapter 42');
		const close = Array.from(target.querySelectorAll('button')).find(
			(button) => button.textContent === 'Close Project',
		);
		check(!!close && !close.disabled);
		close.click();
		await wait(performance.now() + 30_000, () => closed.promise);
		check(display.signal.aborted && !output.textContent);
	} finally {
		observer.disconnect();
		display.stop();
		await workspace.destroy();
	}
}
