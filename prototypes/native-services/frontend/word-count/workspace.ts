import { mount, unmount } from 'svelte';
import LocalProjectWorkspace from '../../../../src/lib/editor/local-project/LocalProjectWorkspace.svelte';
import { ProjectOutlineSlot } from '../../../../src/lib/editor/local-project/outline/project-outline.svelte';
import { InsertElementsSlot } from '../../../../src/lib/editor/local-project/insert-elements/insert-elements.svelte';
import { createWriter, type WriterTransport } from './writer';
import { captureEditor } from './editor';
import type { Send } from '../capture/upload';

export function mountWorkspace(
	target: HTMLElement,
	session: string,
	send: WriterTransport,
	upload: Send,
) {
	const project = createWriter(session, send);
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
		capture: captureEditor(session, project.opening, upload),
		loads: project.loads,
		destroy: () => unmount(component),
	};
}
