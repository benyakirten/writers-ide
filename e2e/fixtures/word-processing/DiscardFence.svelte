<script lang="ts">
	import { flushSync, onMount, tick } from 'svelte';
	import { DndContext } from '@dnd-kit-svelte/core';
	import { Plugin, TextSelection } from 'prosemirror-state';
	import { undoDepth } from 'prosemirror-history';
	import MainView from '$lib/editor/MainView.svelte';
	import ProseMirrorView from '$lib/editor/prosemirror/view/ProseMirrorView.svelte';
	import Editors from '$lib/editor/prosemirror/prose-mirror-editor.svelte';
	import TabState from '$lib/editor/state/tabs/tab-state.svelte';
	import TabRegistry from '$lib/editor/state/tabs/tab-state-registry.svelte';
	import {
		workspaceDiscardFence,
		type WorkspaceDiscardCapture,
	} from '$lib/editor/state/workspace-discard-fence.svelte';
	import { TransactionHandlerRegistry } from '$lib/editor/prosemirror/view/editor';
	import { PageObserver } from '$lib/editor/state/pagination/page-observer.svelte';
	import { PageQueue } from '$lib/components/pagination/queue.svelte';
	import Paginator from '$lib/components/pagination/Paginator.svelte';
	import { BundledApplicationSession } from '$lib/plugins/bundled/bundled-application-session';
	import Shortcuts from '$lib/services/shortcuts.svelte';
	import { builtInShortcuts } from '../../../src/routes/shortcuts';

	const bufferIds = ['discard-first', 'discard-second'];
	const componentName = 'ProseMirror';
	const visibilityOwner = Symbol('fixture');
	let ready = $state(false);
	let prepared = $state(false);
	let closed = false;
	let cleanupAtShutdown = false;
	let summary = $state('');
	let failure = $state('');
	let session: BundledApplicationSession;
	let preparation: ReturnType<BundledApplicationSession['prepareClose']> | undefined;
	let promise: Promise<WorkspaceDiscardCapture> | undefined;
	let capture: WorkspaceDiscardCapture | undefined;
	let samePromise = false;
	let sameCapture = false;
	let synchronousCutoff = false;
	let queuedDone = false;
	let jobsAtCutoff = 0;
	let handlers = 0;
	let appends = 0;
	let handlersAtCutoff = 0;
	let appendsAtCutoff = 0;
	const mountedDOM = new Map<string, HTMLElement>();
	const baselinePlugins = new Map<string, readonly Plugin[]>();

	function entries() {
		return bufferIds.flatMap((id) => Editors.getViews(id));
	}
	function inspect() {
		const views = entries().map(({ viewId, documentId, view }) => {
			const captured = capture?.views.find((entry) => entry.viewId === viewId);
			const observer = PageObserver.map[viewId];
			const baseline = baselinePlugins.get(viewId) ?? [];
			return {
				viewId,
				documentId,
				text: view.state.doc.textContent,
				doc: view.state.doc.toJSON(),
				selection: view.state.selection.toJSON(),
				marks: view.state.storedMarks?.map((mark) => mark.type.name) ?? [],
				undo: undoDepth(view.state),
				plugins: view.state.plugins.length,
				baselinePlugins: baseline.length,
				editable: view.editable,
				composing: view.composing,
				mounted: !view.isDestroyed && view.dom.isConnected,
				sameDOM: mountedDOM.get(viewId) === view.dom,
				capturedDoc: captured?.state.doc === view.state.doc,
				capturedSelection: captured?.state.selection === view.state.selection,
				capturedMarks: captured?.state.storedMarks === view.state.storedMarks,
				capturedPluginState:
					!!captured &&
					view.state.plugins.every(
						(plugin) => plugin.getState(view.state) === plugin.getState(captured.state),
					),
				pages: view.state.doc.childCount,
				settled: !!observer && observer.paginatedTo >= PageObserver.target(observer),
			};
		});
		const management = session?.management.snapshot();
		summary = JSON.stringify({
			confirmed: workspaceDiscardFence.confirmed,
			prepared,
			closed,
			cleanupAtShutdown,
			samePromise,
			sameCapture,
			synchronousCutoff,
			queuedDone,
			jobsAtCutoff,
			handlers,
			appends,
			handlersAtCutoff,
			appendsAtCutoff,
			jobs: PageQueue.jobs.length,
			buffers: TabState.windows.map(({ id, name }) => ({ id, name })),
			componentPinned: TabRegistry.get(componentName) === ProseMirrorView,
			visible: TabRegistry.isVisible(componentName),
			captureFrozen:
				!!capture &&
				Object.isFrozen(capture) &&
				Object.isFrozen(capture.views) &&
				Object.isFrozen(capture.buffers) &&
				capture.views.every(Object.isFrozen) &&
				capture.buffers.every(Object.isFrozen),
			capturedBuffers: capture?.buffers,
			capturedViews: capture?.views.map(({ viewId, documentId }) => ({ viewId, documentId })),
			unavailable: management?.unavailable,
			adapterErrors: management?.adapterErrors,
			views,
		});
	}
	function selectStart(index: number) {
		const { view } = entries()[index];
		view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, 2)));
		view.focus();
	}
	function setStoredMark() {
		const { view } = entries()[0];
		view.dispatch(view.state.tr.setStoredMarks([view.state.schema.marks.italic.create()]));
	}
	async function prepare() {
		preparation = session.prepareClose();
		await preparation.settled;
		prepared = true;
		inspect();
	}
	async function cancel() {
		if (!preparation) {
			throw new Error('Prepare the test session first');
		}
		await preparation.resume();
		preparation = undefined;
		prepared = false;
		inspect();
	}
	async function confirm(queueLate = false) {
		const late = entries().map(({ view }) => ({
			view,
			text: view.state.tr.insertText('REJECTED-LATE', 2),
			selection: view.state.tr
				.setSelection(TextSelection.create(view.state.doc, 3))
				.setMeta('fixture-append', true),
			format: view.state.tr.addMark(2, 3, view.state.schema.marks.bold.create()),
		}));
		PageObserver.invalidateAll();
		flushSync();
		jobsAtCutoff = PageQueue.jobs.length;
		handlersAtCutoff = handlers;
		appendsAtCutoff = appends;
		if (queueLate) {
			queueMicrotask(() => {
				for (const { view, text, selection, format } of late) {
					view.dispatch(text);
					view.dispatch(selection);
					view.dispatch(format);
				}
				queuedDone = true;
			});
		}
		promise = workspaceDiscardFence.confirmDiscard();
		synchronousCutoff = workspaceDiscardFence.confirmed;
		samePromise = promise === workspaceDiscardFence.confirmDiscard();
		capture = await promise;
		sameCapture = capture === (await workspaceDiscardFence.confirmDiscard());
		await tick();
		inspect();
	}
	async function removeMetadata() {
		TabRegistry.setVisibility(componentName, visibilityOwner, false);
		TabRegistry.deregister(componentName);
		TabRegistry.releaseVisibility(componentName, visibilityOwner);
		for (const { viewId, documentId } of entries()) {
			TabState.remove(documentId);
			Editors.deregister(viewId);
		}
		await tick();
		inspect();
	}
	async function shutdown() {
		await session.shutdown();
		cleanupAtShutdown = entries().every(({ viewId, view }) => {
			const baseline = baselinePlugins.get(viewId) ?? [];
			return (
				view.state.plugins.length === baseline.length &&
				view.state.plugins.every((plugin, index) => plugin === baseline[index])
			);
		});
		closed = true;
		await tick();
		inspect();
	}
	async function run(action: () => void | Promise<void>) {
		try {
			await action();
		} catch (error) {
			failure = String(error);
		}
	}
	onMount(() => {
		Shortcuts.add(builtInShortcuts);
		TabRegistry.register({ component: ProseMirrorView }, componentName);
		TabRegistry.setVisibility(componentName, visibilityOwner, true);
		for (const id of bufferIds) {
			TabState.create(componentName, id);
		}
		const sentinel = new Plugin({
			appendTransaction(transactions, _old, state) {
				appends++;
				if (transactions.some((transaction) => transaction.getMeta('fixture-append'))) {
					return state.tr.insertText('REJECTED-APPEND', 2);
				}
				return null;
			},
		});
		TransactionHandlerRegistry.set('discard-fixture', (_view, transaction) => {
			handlers++;
			return transaction;
		});
		void tick().then(() => {
			for (const { viewId, view } of entries()) {
				view.updateState(view.state.reconfigure({ plugins: [...view.state.plugins, sentinel] }));
				baselinePlugins.set(viewId, view.state.plugins);
				mountedDOM.set(viewId, view.dom);
			}
			session = new BundledApplicationSession();
			ready = true;
			inspect();
		});
		return () => {
			TransactionHandlerRegistry.delete('discard-fixture');
			void session?.shutdown();
		};
	});
</script>

<section data-testid="discard-fence-fixture">
	<p>
		Browser-only test controls. Cancel resumes plugin preparation. These controls do not request
		native consent.
	</p>
	{#if ready}
		<Paginator />
		<button onclick={() => selectStart(0)}>Focus first start</button>
		<button onclick={() => selectStart(1)}>Focus second start</button>
		<button onclick={setStoredMark}>Set stored typing mark</button>
		<button onclick={() => run(prepare)}>Prepare test session</button>
		<button onclick={() => run(cancel)}>Cancel test preparation</button>
		<button onclick={() => run(() => confirm())}>Confirm test discard</button>
		<button onclick={() => run(() => confirm(true))}>Queue roots and confirm</button>
		<button onclick={() => run(removeMetadata)}>Remove presentation metadata</button>
		<button onclick={() => run(shutdown)}>Shutdown real session</button>
		<button data-testid="inspect-discard-fence" onclick={inspect}>Inspect discard fence</button>
	{/if}
	<output data-testid="discard-fence-state">{summary}</output>
	<output data-testid="discard-fence-error">{failure}</output>
	<div class="workspace"><DndContext><MainView /></DndContext></div>
</section>

<style>
	output {
		display: block;
		overflow-wrap: anywhere;
	}
	[data-testid='discard-fence-state'] {
		max-height: 80px;
		overflow: auto;
	}
	.workspace {
		display: flex;
		height: 640px;
	}
	.workspace :global(.ProseMirror) {
		border: 0;
		margin: 0;
		padding: 0;
		min-height: 0;
		font: 16px / 20px serif;
		white-space: pre-wrap;
	}
	.workspace :global(.prosemirror-page) {
		box-sizing: border-box;
		width: 440px;
		height: 320px;
		padding: 24px 36px;
		border: 1px solid #888;
		margin: 0 0 16px;
		background: white;
	}
	.workspace :global(.prosemirror-page > p) {
		margin: 0;
	}
</style>
