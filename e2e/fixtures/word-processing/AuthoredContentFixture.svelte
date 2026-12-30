<script lang="ts">
	import { onDestroy } from 'svelte';
	import type { Node } from 'prosemirror-model';
	import { EditorState } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import { schema } from '$lib/editor/prosemirror/view/schema';
	import { PageLayoutManager } from '$lib/editor/state/pagination/page-layout.svelte';
	import { decodeAuthoredContent, encodeAuthoredContent } from './authored-content-probe';

	const layout = new PageLayoutManager();
	const views: EditorView[] = [];
	let narrow: HTMLElement;
	let wide: HTMLElement;
	let reopened: HTMLElement;
	let output = $state('');
	let headingOutput = $state('');

	function longText(): Node {
		const sentence = 'The map shows the harbor before dawn and the road through the hills. ';
		const text = sentence.repeat(22).trimEnd();
		return schema.text(text, [schema.mark('bold')]);
	}

	function sample(explicitBreak: boolean): Node {
		const body = schema.node('paragraph', { indent: 2, align: 'center' }, longText());
		const final = schema.node(
			'paragraph',
			null,
			schema.text('The next passage starts here.', [schema.mark('italic')]),
		);
		const blocks = explicitBreak ? [body, schema.node('pageEnd'), final] : [body, final];
		const page = schema.node('page', { index: 0 }, blocks);
		return schema.node('doc', null, page);
	}

	function paginate(id: string, target: HTMLElement, doc: Node) {
		const view = new EditorView(target, { state: EditorState.create({ doc }) });
		views.push(view);
		let steps = 0;
		for (const _next of layout.paginateRange(id, view, 0, 32)) {
			steps++;
			if (steps >= 32) {
				throw new Error(`${id} exceeded the pagination proof's step bound`);
			}
		}
		const paginated = view.state.doc;
		let peers = 0;
		for (const page of paginated.children) {
			if (page.firstChild?.attrs.peer === true) {
				peers++;
			}
		}
		const overflowingPages = Array.from(view.dom.children).filter(pageOverflows);
		return {
			pages: paginated.childCount,
			peers,
			overflowingPages: overflowingPages.length,
			raw: JSON.stringify(paginated.toJSON()),
			authored: encodeAuthoredContent(paginated),
		};
	}

	function pageOverflows(page: Element): boolean {
		if (!(page instanceof HTMLElement)) {
			throw new Error('Expected an HTML page');
		}
		const bottom = layout.calculatePageBottom(page);
		return Array.from(page.children).some(
			(block) => block.getBoundingClientRect().bottom > bottom + 0.5,
		);
	}

	function clearViews() {
		for (const view of views) {
			view.destroy();
		}
		views.length = 0;
	}

	function runProof() {
		clearViews();
		const input = sample(true);
		const authoredBaseline = encodeAuthoredContent(input);
		const narrowLayout = paginate('authored-content-narrow', narrow, input);
		const wideLayout = paginate('authored-content-wide', wide, input);
		const restored = decodeAuthoredContent(narrowLayout.authored);
		const bootstrap = { singlePage: restored.childCount === 1, matchesInput: restored.eq(input) };
		const reopenedLayout = paginate('authored-content-reopened', reopened, restored);
		output = JSON.stringify({
			authoredBaseline,
			withoutExplicitBreak: encodeAuthoredContent(sample(false)),
			narrow: narrowLayout,
			wide: wideLayout,
			bootstrap,
			reopened: reopenedLayout,
		});
	}

	function runHeadingProof() {
		clearViews();
		const heading = schema.node('heading', { level: 2 }, longText());
		const page = schema.node('page', { index: 0 }, heading);
		const input = schema.node('doc', null, page);
		const narrowLayout = paginate('authored-content-heading', narrow, input);
		headingOutput = JSON.stringify({
			baseline: encodeAuthoredContent(input),
			narrow: narrowLayout,
		});
	}

	onDestroy(clearViews);
</script>

<h1>Authored content round-trip proof</h1>
<button onclick={runProof}>Compare layouts</button>
<button onclick={runHeadingProof}>Check split heading</button>
<output data-testid="authored-content-result" hidden>{output}</output>
<output data-testid="authored-heading-result" hidden>{headingOutput}</output>
<div class="layouts">
	<section aria-label="Narrow layout" class="narrow" bind:this={narrow}></section>
	<section aria-label="Wide layout" class="wide" bind:this={wide}></section>
	<section aria-label="Reopened layout" class="narrow" bind:this={reopened}></section>
</div>

<style>
	.layouts {
		display: flex;
		gap: 12px;
	}
	.layouts :global(.ProseMirror) {
		font: 16px / 20px monospace;
		white-space: pre-wrap;
	}
	.layouts :global(.prosemirror-page) {
		box-sizing: border-box;
		height: 256px;
		padding: 12px;
		border: 1px solid;
		margin-bottom: 12px;
	}
	.narrow :global(.prosemirror-page) {
		width: 280px;
	}
	.wide :global(.prosemirror-page) {
		width: 520px;
	}
	.layouts :global(.prosemirror-page > p),
	.layouts :global(.prosemirror-page > h2) {
		margin: 0;
	}
</style>
