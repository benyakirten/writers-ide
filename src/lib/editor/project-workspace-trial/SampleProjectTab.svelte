<script lang="ts">
	import { onMount } from 'svelte';
	import { EditorView } from 'prosemirror-view';
	import type { TabComponentProps } from '../state/tab-state-registry.svelte';
	import { createSampleDraft } from './draft';
	import SamplePagePreview from './SamplePagePreview.svelte';
	import SampleSaveTrial from './SampleSaveTrial.svelte';
	import type { DraftSnapshot } from './simulated-writer';
	import { sampleProject } from './sample';

	const { id, tabs }: TabComponentProps = $props();
	let draft = $state.raw(createSampleDraft());
	let revision = $state(0);
	let editorHost: HTMLDivElement;

	function capture(): DraftSnapshot {
		return { revision, doc: draft.doc };
	}

	onMount(() => {
		const view = new EditorView(editorHost, {
			state: draft,
			attributes: {
				role: 'textbox',
				'aria-multiline': 'true',
				'aria-label': 'Edit Chapter Five',
			},
			handleDOMEvents: {
				focus() {
					tabs.activate(id);
					return false;
				},
			},
			dispatchTransaction(this: EditorView, transaction) {
				const next = draft.apply(transaction);
				if (next.doc !== draft.doc) {
					revision++;
				}
				draft = next;
				this.updateState(draft);
			},
		});
		return () => view.destroy();
	});
</script>

<section class="sample" aria-label="Sample project">
	<h2>Sample project</h2>
	<nav aria-label="Project outline">
		<ul>
			<li>
				<span>{sampleProject.series}</span>
				<ul>
					<li>
						<span>{sampleProject.book}</span>
						<ul>
							<li aria-current="true">{sampleProject.chapter}</li>
						</ul>
					</li>
				</ul>
			</li>
		</ul>
	</nav>
	<section aria-label="Authored chapter">
		<h3>Authored chapter</h3>
		<div class="draft" bind:this={editorHost}></div>
	</section>
	<SampleSaveTrial {revision} {capture} />
	{#if tabs.active === id}
		{#key draft.doc}
			<SamplePagePreview {id} doc={draft.doc} />
		{/key}
	{/if}
</section>

<style>
	.sample {
		box-sizing: border-box;
		height: 100%;
		overflow: auto;
		padding: 1rem;
		border-inline-start: 1px solid hsl(var(--border));
	}

	.sample > :not(:first-child) {
		margin-block-start: 1rem;
	}

	ul {
		list-style: disc;
		padding-inline-start: 1.5rem;
	}

	[aria-current='true'] {
		font-weight: bold;
	}

	.draft :global(.ProseMirror) {
		border: 1px solid hsl(var(--border));
		padding: 0.5rem;
	}

	.draft :global([data-authored-page-break]) {
		margin-block: 0.5rem;
		border-block-start: 1px dashed currentColor;
	}
</style>
