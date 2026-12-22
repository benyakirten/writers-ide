<script lang="ts">
	import type { Node } from 'prosemirror-model';
	import { EditorState } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';

	type Props = { doc: Node; label: string; activate: () => void };
	const { doc, label, activate }: Props = $props();

	function renderChapter(host: HTMLElement, document: Node) {
		const view = new EditorView(host, {
			state: EditorState.create({ doc: document }),
			editable: () => false,
			attributes: { tabindex: '0', 'aria-label': label },
			dispatchTransaction() {},
			handleDOMEvents: {
				focus() {
					activate();
					return false;
				},
			},
		});
		return { destroy: () => view.destroy() };
	}
</script>

<section aria-label="Authored chapter">
	<h3>Authored chapter</h3>
	<div use:renderChapter={doc}></div>
</section>
