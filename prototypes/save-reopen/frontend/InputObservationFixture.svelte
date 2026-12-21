<script lang="ts">
	import { onMount } from 'svelte';
	import { schema } from 'prosemirror-schema-basic';
	import { EditorState } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import 'prosemirror-view/style/prosemirror.css';

	type TraceEntry = {
		sequence: number;
		kind: string;
		composing: boolean;
		model: string;
		trusted?: boolean;
		inputType?: string;
		isComposing?: boolean;
		data?: string | null;
	};

	const initialText = 'Sample text: ';
	const traceLimit = 128;
	const observedEvents = [
		'compositionstart',
		'compositionupdate',
		'compositionend',
		'beforeinput',
		'input',
		'focus',
		'blur',
	];
	let host: HTMLElement;
	let view: EditorView | undefined;
	let sequence = 0;
	let report = $state('');
	let closeObservation = $state<'active-composition' | 'no-active-composition'>();
	const trace: TraceEntry[] = [];

	function record(kind: string, event?: Event): void {
		if (!view || trace.length === traceLimit) {
			return;
		}
		sequence++;
		const entry: TraceEntry = {
			sequence,
			kind,
			composing: view.composing,
			model: view.state.doc.textContent.slice(0, 256),
		};
		if (event) {
			entry.trusted = event.isTrusted;
		}
		if (event instanceof InputEvent) {
			entry.inputType = event.inputType;
			entry.isComposing = event.isComposing;
		}
		if (event instanceof InputEvent || event instanceof CompositionEvent) {
			entry.data = event.data?.slice(0, 256) ?? null;
		}
		trace.push(entry);
	}

	function observe(event: Event): void {
		record(event.type, event);
	}

	function observeNativeClose(): void {
		if (!view) {
			return;
		}
		closeObservation = view.composing ? 'active-composition' : 'no-active-composition';
		record('native-close-delivered');
	}

	function showTrace(): void {
		report = JSON.stringify(
			{
				userAgent: navigator.userAgent,
				limitReached: trace.length === traceLimit,
				initialText,
				currentModel: view?.state.doc.textContent.slice(0, 256),
				trace,
			},
			null,
			2,
		);
	}

	function createSampleState(): EditorState {
		const doc = schema.node('doc', null, [
			schema.node('paragraph', null, schema.text(initialText)),
		]);
		return EditorState.create({ doc });
	}

	function reset(): void {
		view?.updateState(createSampleState());
		trace.length = 0;
		sequence = 0;
		report = '';
		closeObservation = undefined;
	}

	onMount(() => {
		view = new EditorView(host, {
			state: createSampleState(),
			attributes: { 'aria-label': 'Sample editor' },
			dispatchTransaction(transaction) {
				if (!view) {
					return;
				}
				const next = view.state.apply(transaction);
				view.updateState(next);
				if (transaction.docChanged) {
					record('model-edit');
				}
			},
		});
		for (const event of observedEvents) {
			host.addEventListener(event, observe, true);
		}
		window.addEventListener('wide-fixture-close-request', observeNativeClose);
		return () => {
			view?.destroy();
			view = undefined;
			for (const event of observedEvents) {
				host.removeEventListener(event, observe, true);
			}
			window.removeEventListener('wide-fixture-close-request', observeNativeClose);
		};
	});
</script>

<h1>Input observation fixture</h1>
<p>
	Use short sample text only. This probe does not save or reload. Stop the fixture from the terminal
	when finished.
</p>
<div class="sample" bind:this={host}></div>
<p role="status" data-testid="input-close-status">
	{#if closeObservation === 'active-composition'}
		Close was blocked during active composition. Confirm or cancel the candidate, then request Close
		again.
	{:else if closeObservation === 'no-active-composition'}
		No active composition was observed at this Close request. The fixture stays open.
	{/if}
</p>
<input
	aria-label="Move focus here"
	readonly
	value="Move focus here"
	onpointerdown={(event) => record('focus-target-pressed', event)}
	onclick={(event) => record('focus-target-clicked', event)}
/>
<button onmousedown={(event) => event.preventDefault()} onclick={showTrace}>Show trace</button>
<button onclick={reset}>Reset sample</button>
<pre data-testid="input-observation-report">{report}</pre>

<style>
	.sample {
		border: 1px solid;
		min-height: 6rem;
		padding: 0 0.75rem;
	}
	pre {
		max-height: 40vh;
		overflow: auto;
	}
</style>
