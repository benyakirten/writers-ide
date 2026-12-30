<script lang="ts">
	import { onMount } from 'svelte';
	import type { Node } from 'prosemirror-model';
	import type { Command } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import { bold, createEditorState, italic } from './document';
	import InsertElementsMount from './insert-elements/InsertElementsMount.svelte';
	import {
		applyElementAction,
		type ElementAction,
		type InsertElementsSlot,
	} from './insert-elements/insert-elements.svelte';

	const {
		doc,
		onEdit,
		onComposition,
		elementsSlot,
	}: {
		doc: Node;
		onEdit: (doc: Node) => void;
		onComposition: (active: boolean) => void;
		elementsSlot: InsertElementsSlot;
	} = $props();

	let host: HTMLDivElement;
	let view: EditorView | undefined;
	const tools = [
		{ label: 'Bold', command: bold },
		{ label: 'Italic', command: italic },
	];

	function run(command: Command): void {
		if (!view || view.composing) {
			return;
		}
		view.focus();
		command(view.state, view.dispatch, view);
	}

	let composing = $state(false);

	function runElement(action: ElementAction): void {
		if (view && !composing && !view.composing) {
			applyElementAction(view, action);
		}
	}

	onMount(() => {
		let compositionFrame = 0;
		function waitForComposition(target: EditorView): void {
			if (target.composing) {
				compositionFrame = requestAnimationFrame(() => waitForComposition(target));
				return;
			}
			composing = false;
			onComposition(false);
		}

		view = new EditorView(host, {
			state: createEditorState(doc),
			attributes: { role: 'textbox', 'aria-label': 'Chapter text', 'aria-multiline': 'true' },
			handleDOMEvents: {
				compositionstart() {
					cancelAnimationFrame(compositionFrame);
					composing = true;
					onComposition(true);
					return false;
				},
				compositionend(target) {
					compositionFrame = requestAnimationFrame(() => waitForComposition(target));
					return false;
				},
			},
			dispatchTransaction(this: EditorView, transaction) {
				const previous = this.state.doc;
				const next = this.state.apply(transaction);
				this.updateState(next);
				if (next.doc !== previous) {
					onEdit(next.doc);
				}
			},
		});
		return () => {
			cancelAnimationFrame(compositionFrame);
			view?.destroy();
			view = undefined;
		};
	});
</script>

<div class="tools" role="group" aria-label="Text formatting">
	{#each tools as { label, command } (label)}
		<button
			type="button"
			onmousedown={(event) => event.preventDefault()}
			onclick={() => run(command)}
		>
			{label}
		</button>
	{/each}
</div>
<InsertElementsMount slot={elementsSlot} locked={composing} run={runElement} />
<div class="draft" bind:this={host}></div>

<style>
	.tools {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		margin-block: 0.5rem;
	}

	button {
		border: 1px solid hsl(var(--border));
		border-radius: 0.25rem;
		padding: 0.25rem 0.5rem;
	}

	.draft :global(.ProseMirror) {
		min-height: 16rem;
		padding: 1rem;
		border: 1px solid hsl(var(--border));
		line-height: 1.6;
		overflow-wrap: anywhere;
	}

	.draft :global(h2) {
		font-size: 1.35em;
		font-weight: bold;
	}

	.draft :global([data-authored-page-break]) {
		margin-block: 0.75rem;
		border-block-start: 1px dashed currentColor;
	}
</style>
