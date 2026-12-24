<script lang="ts">
	import type { Node } from 'prosemirror-model';
	import { EditorState } from 'prosemirror-state';
	import { EditorView } from 'prosemirror-view';
	import { onMount, tick } from 'svelte';
	import type { ObserveChapterView, ObserveUndo } from './bulk-undo-benchmark';
	import { enableScrollLayout } from './bulk-undo-scroll-layout';
	import { BulkUndoSession } from './bulk-undo-session';
	import { incrementalNative, type IncrementalItem } from './incremental-protocol';
	import 'prosemirror-view/style/prosemirror.css';
	import './style.css';

	const benchmark = window.__WIDE_BULK_UNDO_BENCHMARK__;
	let root: HTMLDivElement;
	let session: BulkUndoSession | undefined;
	let observeUndo: ObserveUndo | undefined;
	let observeChapter: ObserveChapterView | undefined;
	let live = $state.raw<BulkUndoSession['current']>();
	let failure = $state('');
	let mounted = false;
	const outline = $derived(groupOutline(live?.catalog.items ?? []));

	function groupOutline(items: readonly IncrementalItem[]) {
		const byParent = new Map<string | null, IncrementalItem[]>();
		for (const item of items) {
			const siblings = byParent.get(item.parentId);
			if (siblings) {
				siblings.push(item);
			} else {
				byParent.set(item.parentId, [item]);
			}
		}
		return byParent;
	}

	function refresh(): void {
		if (mounted && session) {
			live = session.current;
			observeUndo?.(live);
		}
	}

	async function undo(): Promise<void> {
		failure = '';
		try {
			const changed = await session?.undo();
			if (mounted && changed === false) {
				failure = 'Undo did not change the working point.';
			}
		} catch (cause) {
			failure = String(cause);
		}
	}

	async function selectChapter(itemId: string): Promise<void> {
		failure = '';
		try {
			await session?.selectChapter(itemId);
		} catch (cause) {
			failure = String(cause);
		}
	}

	function showChapter(host: HTMLElement, { doc, historical }: { doc: Node; historical: boolean }) {
		const state = EditorState.create({ doc });
		const presentation = historical ? benchmark?.presentation : undefined;
		if (presentation === 'state-only') {
			host.dataset.chapterPresentation = 'state-only';
			return;
		}
		if (presentation === 'layout-capped') {
			host.classList.add('bulk-undo-layout-capped');
		}
		const disposeScrollLayout =
			presentation === 'scroll-layout' ? enableScrollLayout(host) : undefined;
		const parent = presentation === 'detached' ? host.ownerDocument.createElement('div') : host;
		const observer = historical ? observeChapter : undefined;
		const hostConnected = parent.isConnected;
		const started = observer ? performance.now() : 0;
		const editor = new EditorView(parent, {
			state,
			editable: () => false,
			dispatchTransaction(transaction) {
				if (!transaction.docChanged) {
					editor.updateState(editor.state.apply(transaction));
				}
			},
		});
		observer?.({ editor, hostConnected, constructMs: performance.now() - started });
		return {
			destroy() {
				disposeScrollLayout?.();
				editor.destroy();
			},
		};
	}

	async function open(
		port: Parameters<typeof BulkUndoSession.open>[0],
		observe?: ObserveUndo,
		observeView?: ObserveChapterView,
	) {
		observeUndo = observe;
		observeChapter = observeView;
		try {
			const opened = await BulkUndoSession.open(port, refresh);
			if (!mounted) {
				opened.dispose();
				return;
			}
			session = opened;
			refresh();
			await tick();
			return opened;
		} catch (cause) {
			failure = String(cause);
			throw cause;
		}
	}

	async function start(): Promise<void> {
		if (benchmark) {
			const { runBulkUndoBenchmark } = await import('./bulk-undo-benchmark');
			if (mounted) {
				await runBulkUndoBenchmark(root, open, benchmark);
			}
			return;
		}
		if (window.__WIDE_FIXTURE_SMOKE__) {
			const { runBulkUndoSmoke } = await import('./bulk-undo-smoke');
			if (mounted) {
				await runBulkUndoSmoke(root, open);
			}
			return;
		}
		try {
			await open(incrementalNative);
		} catch {
			// The fixture already displays the open failure.
		}
	}

	onMount(() => {
		mounted = true;
		void start();
		return () => {
			mounted = false;
			session?.dispose();
		};
	});
</script>

{#snippet spinner()}
	<span class="loading-spinner" aria-hidden="true"></span>
{/snippet}

{#snippet outlineItems(parentId: string | null)}
	{@const items = outline.get(parentId)}
	{#if items}
		<ul>
			{#each items as item (item.id)}
				<li data-item-id={item.id}>
					{#if item.kind === 'chapter'}
						<button
							disabled={live?.undoPending}
							aria-current={live?.view.target.itemId === item.id ? 'true' : undefined}
							onclick={() => selectChapter(item.id)}>{item.title}</button
						>
					{:else}
						{item.title}
					{/if}
					{#if item.bodyVersion !== null}
						<small>Version {item.bodyVersion}</small>
					{/if}
					{@render outlineItems(item.id)}
				</li>
			{/each}
		</ul>
	{/if}
{/snippet}

<div bind:this={root}>
	<h1>Incremental Bulk Undo</h1>
	<p>Read-only generated project. Undo changes the working point, not the saved point.</p>
	{#if failure}
		<p role="alert">{failure}</p>
	{/if}
	{#if live}
		<p>
			Working point {live.catalog.point}. Saved point {live.catalog.savedPoint}, revision {live
				.catalog.revision}.
		</p>
		<p>Late chapter responses ignored: {live.ignoredLoads}.</p>
		<div class="controls">
			<button id="bulk-undo" disabled={live.undoPending || !live.canUndo} onclick={undo}
				>Undo</button
			>
			{#if live.undoPending}
				<span role="status">{@render spinner()}Reading the parent outline…</span>
			{/if}
		</div>
		<div class="workspace">
			<section aria-label="Project outline" id="outline">
				<h2>Project outline</h2>
				<div class="outline-items">{@render outlineItems(null)}</div>
			</section>
			<section
				id="bulk-undo-chapter-view"
				aria-labelledby="bulk-undo-chapter-title"
				data-point={live.view.target.point}
				data-item-id={live.view.target.itemId}
				data-body-version={live.view.target.bodyVersion}
				data-state={live.view.kind}
			>
				<h2 id="bulk-undo-chapter-title">{live.view.target.title}</h2>
				{#if live.view.kind === 'loading'}
					<p role="status">
						{#key live.view.target}
							{@render spinner()}
						{/key}
						Loading {live.view.target.title}…
					</p>
				{:else if live.view.kind === 'error'}
					<p role="alert">{live.view.message}</p>
				{:else if live.view.doc}
					{#key live.view.doc}
						<div
							use:showChapter={{
								doc: live.view.doc,
								historical: live.catalog.point !== live.catalog.savedPoint,
							}}
						></div>
					{/key}
				{/if}
			</section>
		</div>
	{:else if !failure}
		<p role="status">{@render spinner()}Opening the catalog and Chapter Five…</p>
	{/if}
</div>

<style>
	.outline-items {
		max-block-size: 28rem;
		overflow-y: auto;
	}

	:global(.bulk-undo-scroll-layout) {
		max-block-size: 28rem;
		overflow-y: auto;
	}

	:global(.bulk-undo-layout-capped .ProseMirror > .prosemirror-page > :nth-child(n + 41)) {
		display: none;
	}

	.loading-spinner {
		display: inline-block;
		inline-size: 0.8em;
		block-size: 0.8em;
		margin-inline-end: 0.45em;
		box-sizing: border-box;
		border: 0.12em solid currentColor;
		border-inline-end-color: transparent;
		border-radius: 50%;
		visibility: hidden;
		animation: loading-spin 850ms linear 150ms infinite;
	}

	@keyframes loading-spin {
		from {
			visibility: visible;
			transform: rotate(0deg);
		}
		to {
			visibility: visible;
			transform: rotate(360deg);
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.loading-spinner {
			animation: loading-reveal 1ms 150ms forwards;
		}
	}

	@keyframes loading-reveal {
		to {
			visibility: visible;
		}
	}
</style>
