<script lang="ts">
	import { onMount } from 'svelte';
	import { Selection } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import type { TabComponentProps } from '../state/tab-state-registry.svelte';
	import { createSampleDraft } from './draft';
	import { isDesktopReopenTrial, isDesktopSaveTrial } from './desktop-mode';
	import SamplePagePreview from './SamplePagePreview.svelte';
	import SampleSaveTrial from './SampleSaveTrial.svelte';
	import type { DraftSnapshot } from './simulated-writer';
	import { sampleProject } from './sample';

	const { id, tabs }: TabComponentProps = $props();
	const desktop = isDesktopSaveTrial();
	const reopen = isDesktopReopenTrial();
	let draft = $state.raw(reopen ? null : createSampleDraft());
	let revision = $state(0);
	let editorHost = $state<HTMLDivElement>();
	let desktopEditor: EditorView | undefined;

	function prepend(text: string): void {
		const view = desktopEditor;
		if (!view) {
			throw new Error('The desktop sample editor is not mounted.');
		}
		view.focus();
		const selection = Selection.atStart(view.state.doc);
		view.dispatch(view.state.tr.setSelection(selection));
		view.pasteText(text);
	}

	function capture(): DraftSnapshot {
		if (!draft) {
			throw new Error('No editable sample draft is open.');
		}
		return { revision, doc: draft.doc };
	}

	function activate(): void {
		tabs.activate(id);
	}

	onMount(() => {
		if (!draft || !editorHost) {
			return;
		}
		const view = new EditorView(editorHost, {
			state: draft,
			attributes: {
				role: 'textbox',
				'aria-multiline': 'true',
				'aria-label': 'Edit Chapter Five',
			},
			handleDOMEvents: {
				focus() {
					activate();
					return false;
				},
			},
			dispatchTransaction(this: EditorView, transaction) {
				const next = this.state.apply(transaction);
				if (next.doc !== this.state.doc) {
					revision++;
				}
				draft = next;
				this.updateState(draft);
			},
		});
		if (desktop) {
			desktopEditor = view;
		}
		return () => {
			desktopEditor = undefined;
			view.destroy();
		};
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
	{#if reopen}
		{#await import('./DesktopReopenTrial.svelte') then { default: DesktopReopenTrial }}
			<DesktopReopenTrial {id} active={tabs.active === id} {activate} />
		{/await}
	{:else if draft}
		<section aria-label="Authored chapter">
			<h3>Authored chapter</h3>
			<div class="draft" bind:this={editorHost}></div>
		</section>
		{#if desktop}
			{#await import('./DesktopSaveTrial.svelte') then { default: DesktopSaveTrial }}
				<DesktopSaveTrial {revision} {capture} {prepend} />
			{/await}
		{:else}
			<SampleSaveTrial {revision} {capture} />
		{/if}
		{#if tabs.active === id}
			{#key draft.doc}
				<SamplePagePreview {id} doc={draft.doc} />
			{/key}
		{/if}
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
