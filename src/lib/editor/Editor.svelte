<script lang="ts">
	import { onDestroy, onMount, tick, type Snippet } from 'svelte';
	import {
		DndContext,
		DragOverlay,
		KeyboardSensor,
		MouseSensor,
		TouchSensor,
		useSensor,
		useSensors,
		pointerWithin,
		type CollisionDetection,
		type DragEndEvent,
		type DragStartEvent,
		type DragOverEvent,
		type MouseSensorOptions,
		type TouchSensorOptions,
		type Modifier,
	} from '@dnd-kit-svelte/core';
	import DockTarget from '$lib/dnd/DockTarget.svelte';
	import { describeDrop, getDockColor, isSameItemPosition } from '$lib/dnd/dock-feedback';
	import TooltipManager from '$lib/services/tooltip.svelte';
	import TransferHandler, {
		type DockDragSource,
		type DockDropTarget,
		type BarTransferLocation,
	} from './state/docking/bar-transfer-handler.svelte';
	import VerticalBarState, { VerticalBarPosition } from './state/docking/vertical-bar-state.svelte';
	import HorizontalBarState, {
		HorizontalBarPosition,
	} from './state/docking/horizontal-bar-state.svelte';
	import FloaterBarState from './state/docking/floater-state.svelte';
	import MainView from './MainView.svelte';
	import VerticalBar from './bars/VerticalBar.svelte';
	import HorizontalBar from './bars/HorizontalBar.svelte';
	import FloaterBar from './bars/FloaterBar.svelte';
	import VerticalBaseBar from './bars/VerticalBaseBar.svelte';
	import HorizontalBaseBar from './bars/HorizontalBaseBar.svelte';
	import Pointer from '$lib/components/tooltip/Pointer.svelte';
	import Toaster from '$lib/components/toaster/Toaster.svelte';
	import PageLayout from './state/pagination/page-layout.svelte';
	import Paginator from '$lib/components/pagination/Paginator.svelte';

	let {
		onsettings,
		workspaceControls,
		projectWorkspace,
	}: {
		onsettings?: (launcher: HTMLButtonElement) => void;
		workspaceControls?: Snippet;
		projectWorkspace?: Snippet;
	} = $props();

	let active = $state<DockDragSource | null>(null);
	let announcement = $state('');
	let previewLabel = $state('');
	let destination = $state<DockDropTarget | null>(null);
	let rtl = $state(false);
	let releaseTooltipSuppression: (() => void) | undefined;
	const dropDescription = $derived(active ? describeDrop(active, destination, rtl) : '');
	const dropColor = $derived(
		active && destination && !TransferHandler.canDrop(active, destination)
			? 'invalid'
			: getDockColor(destination),
	);
	function restoreTooltips() {
		releaseTooltipSuppression?.();
		releaseTooltipSuppression = undefined;
	}
	onDestroy(restoreTooltips);
	onMount(() => {
		const root = FloaterBarState.root;
		if (!root) {
			return;
		}
		const observer = new ResizeObserver(() => FloaterBarState.fitToRoot());
		observer.observe(root);
		return () => observer.disconnect();
	});
	const sensors = useSensors(
		useSensor<MouseSensorOptions>(MouseSensor, { activationConstraint: { distance: 6 } }),
		useSensor<TouchSensorOptions>(TouchSensor, {
			activationConstraint: { delay: 200, tolerance: 8 },
		}),
		useSensor(KeyboardSensor),
	);

	// Anchor the compact preview to the activator, not the source bar's potentially huge rect.
	const pointerPreview: Modifier = ({ transform, activatorEvent, activeNodeRect }) => {
		if (!activeNodeRect) {
			return transform;
		}
		let x = transform.x + 18;
		let y = transform.y + 20;
		if (activatorEvent instanceof MouseEvent) {
			x += activatorEvent.clientX - activeNodeRect.left;
			y += activatorEvent.clientY - activeNodeRect.top;
		} else if (
			typeof TouchEvent !== 'undefined' &&
			activatorEvent instanceof TouchEvent &&
			activatorEvent.touches[0]
		) {
			x += activatorEvent.touches[0].clientX - activeNodeRect.left;
			y += activatorEvent.touches[0].clientY - activeNodeRect.top;
		}
		const width = Math.min(280, window.innerWidth - 16);
		return {
			...transform,
			x:
				Math.max(8, Math.min(activeNodeRect.left + x, window.innerWidth - width - 8)) -
				activeNodeRect.left,
			y:
				Math.max(8, Math.min(activeNodeRect.top + y, window.innerHeight - 180)) -
				activeNodeRect.top,
		};
	};

	// Prefer specific insertion/interior targets over the encompassing floating surface.
	const collisionDetection: CollisionDetection = (args) => {
		const source = args.active.data?.source as DockDragSource | undefined;
		const candidates = {
			...args,
			droppableContainers: args.droppableContainers.filter(
				(container) => source?.kind !== 'bar' || container.data?.target?.kind !== 'bar',
			),
		};
		const pointerCoordinates = args.pointerCoordinates ?? {
			x: args.collisionRect.left + args.collisionRect.width / 2,
			y: args.collisionRect.top + args.collisionRect.height / 2,
		};
		const hits = pointerWithin({ ...candidates, pointerCoordinates });
		const { x, y } = pointerCoordinates;
		const topElement = document
			.elementsFromPoint(x, y)
			.find((element) => !element.closest('.drag-preview') && !!element.closest('.overlay'));
		const surface = topElement?.closest('.floater, [data-dock], .overlay');
		const surfaceBar = topElement?.closest<HTMLElement>('[data-dock-source-kind="bar"]');
		const overSourceBar = source?.kind === 'item' && surfaceBar?.dataset.dockBarId === source.barId;
		// The floating surface may geometrically overlap the source bar but is not a fallback there.
		const visibleHits = hits.filter((hit) => {
			const container = candidates.droppableContainers.find((entry) => entry.id === hit.id);
			if (container?.data?.target?.kind === 'floating') {
				return !overSourceBar;
			}
			return (
				!args.pointerCoordinates ||
				!surface ||
				container?.node?.closest('.floater, [data-dock], .overlay') === surface
			);
		});
		return visibleHits.sort((a, b) => {
			const first = args.droppableRects.get(a.id);
			const second = args.droppableRects.get(b.id);
			return (
				(first ? first.width * first.height : Infinity) -
				(second ? second.width * second.height : Infinity)
			);
		});
	};

	function resize(event: MouseEvent) {
		if (!active) {
			VerticalBarState.resize(event);
			HorizontalBarState.resize(event);
		}
	}
	function endResize() {
		VerticalBarState.endResize();
		HorizontalBarState.endResize();
	}
	function handleDragStart(event: DragStartEvent) {
		restoreTooltips();
		destination = null;
		active = event.active.data?.source ?? null;
		if (active) {
			releaseTooltipSuppression = TooltipManager.suppress();
			rtl = getComputedStyle(FloaterBarState.root ?? document.body).direction === 'rtl';
			const bar = TransferHandler.getBar(active.location, active.barId);
			if (active.kind === 'item') {
				previewLabel =
					bar?.data.items.find((item) => item.id === active?.itemId)?.title ?? 'Bar item';
			} else if (bar?.title) {
				previewLabel = bar.title;
			} else {
				const titles = bar?.data.items.map((item) => item.title);
				previewLabel = titles?.join(' · ') || 'Empty toolbar';
			}
			announcement = '';
			VerticalBarState.resizedSection = null;
			HorizontalBarState.resizedSection = null;
		}
	}
	function handleDragOver(event: DragOverEvent) {
		destination = event.over?.data?.target ?? null;
	}
	function cancelDrag() {
		restoreTooltips();
		destination = null;
		active = null;
		announcement = 'Move cancelled.';
	}
	function barsAt(location: BarTransferLocation) {
		if (location === 'floating') {
			return FloaterBarState.bars;
		}
		return TransferHandler.isVertical(location)
			? VerticalBarState.bars(location as VerticalBarPosition)
			: HorizontalBarState.bars(location as HorizontalBarPosition);
	}

	function showDockGap(
		location: HorizontalBarPosition | VerticalBarPosition,
		index: number,
	): boolean {
		const source = active;
		if (!source) {
			return false;
		}
		if (source.location !== location) {
			return true;
		}
		const sourceBar = TransferHandler.getBar(location, source.barId);
		if (!sourceBar) {
			return false;
		}
		if (source.kind === 'item' && sourceBar.data.ids.length > 1) {
			return true;
		}
		// Both boundaries leave the toolbar in place once its source slot is removed.
		const sourceIndex = barsAt(location).findIndex(({ id }) => id === source.barId);
		return index !== sourceIndex && index !== sourceIndex + 1;
	}

	async function handleDragEnd(event: DragEndEvent) {
		const source = active;
		let target = event.over?.data?.target as DockDropTarget | undefined;
		const root = FloaterBarState.root;
		if (source && target?.kind === 'floating' && root) {
			const rect = root.getBoundingClientRect();
			const translated = event.active.rect.translated;
			const initial = event.active.rect.initial;
			target = {
				kind: 'floating',
				left: (translated?.left ?? (initial?.left ?? rect.left) + event.delta.x) - rect.left,
				top: (translated?.top ?? (initial?.top ?? rect.top) + event.delta.y) - rect.top,
			};
		}
		const location = target?.kind === 'floating' ? 'floating' : target?.location;
		const previousBarIds = location ? barsAt(location).map((bar) => bar.id) : [];
		const previousIds = new Set(previousBarIds);
		const moved =
			!!source &&
			!!target &&
			!isSameItemPosition(source, target) &&
			TransferHandler.drop(source, target);
		announcement = moved
			? 'Toolbar layout updated.'
			: 'Move cancelled: the destination is unavailable or has insufficient capacity.';
		active = null;
		destination = null;
		restoreTooltips();
		if (moved && source && target && location && event.activatorEvent instanceof KeyboardEvent) {
			const barId =
				source.kind === 'bar'
					? source.barId
					: target.kind === 'bar'
						? target.barId
						: barsAt(location).find((bar) => !previousIds.has(bar.id))?.id;
			await tick();
			requestAnimationFrame(() => {
				const wrapper = Array.from(
					document.querySelectorAll<HTMLElement>('[data-dock-source-kind]'),
				).find(
					(node) =>
						node.dataset.dockSourceKind === source.kind &&
						node.dataset.dockBarId === barId &&
						(source.kind === 'bar' || node.dataset.dockItemId === source.itemId),
				);
				wrapper?.querySelector<HTMLButtonElement>('button.dock-grip')?.focus();
			});
		}
	}
</script>

{#snippet dockGap(
	position: HorizontalBarPosition | VerticalBarPosition,
	index: number,
	vertical: boolean,
)}
	{#if showDockGap(position, index)}
		<DockTarget
			id={`gap-${position}-${index}`}
			target={{ kind: 'dock', location: position, index }}
			class="dock-gap"
			style={vertical ? 'width: 28px; height: 100%;' : 'height: 28px; width: 100%;'}
		/>
	{/if}
{/snippet}

{#snippet horizontalDock(position: HorizontalBarPosition)}
	{@const bars = HorizontalBarState.bars(position)}
	<div class="horizontal-dock" data-dock={position}>
		{#each bars as bar, index (bar.id)}
			{@render dockGap(position, index, false)}
			<HorizontalBar
				{bar}
				{position}
				{index}
				items={bar.data.items}
				canMoveForward={index !== bars.length - 1}
			/>
		{/each}
		{@render dockGap(position, bars.length, false)}
	</div>
{/snippet}

{#snippet verticalDock(position: VerticalBarPosition)}
	{@const bars = VerticalBarState.bars(position)}
	<div class="vertical-dock" data-dock={position}>
		{#each bars as bar, index (bar.id)}
			{@render dockGap(position, index, true)}
			<VerticalBar
				{bar}
				{position}
				{index}
				items={bar.data.items}
				canMoveForward={index !== bars.length - 1}
			/>
		{/each}
		{@render dockGap(position, bars.length, true)}
	</div>
{/snippet}

<!-- Docking targets belong to the fixed workbench; scrolling source toolbars moves their handles. -->
<DndContext
	autoScroll={false}
	{sensors}
	{collisionDetection}
	onDragStart={handleDragStart}
	onDragOver={handleDragOver}
	onDragEnd={handleDragEnd}
	onDragCancel={cancelDrag}
>
	<Paginator />
	<Toaster />
	<Pointer />
	<DockTarget
		id="workbench-floating"
		target={{ kind: 'floating', left: 0, top: 0 }}
		style="width: 100vw; height: 100vh;"
	>
		<div
			bind:this={FloaterBarState.root}
			class="overlay"
			class:drag-active={!!active}
			onmouseupcapture={endResize}
			onmousemovecapture={resize}
			style:--editor-height={`${PageLayout.pageHeight}${PageLayout.units}`}
			style:--editor-width={`${PageLayout.pageWidth}${PageLayout.units}`}
			style:--editor-x-padding={`${PageLayout.pageXMargin}${PageLayout.units}`}
			style:--editor-y-padding={`${PageLayout.pageYMargin}${PageLayout.units}`}
		>
			<HorizontalBaseBar {onsettings} sampleControls={!projectWorkspace} />
			{@render horizontalDock(HorizontalBarPosition.WindowBlockStart)}
			{@render workspaceControls?.()}
			{#each FloaterBarState.visibleBars as bar, index (bar.id)}
				<FloaterBar {bar} {index} items={bar.data.items} />
			{/each}
			<div class="main-container">
				{@render verticalDock(VerticalBarPosition.InlineStart)}
				{#if !projectWorkspace}
					<VerticalBaseBar />
				{/if}
				<main class="main">
					{#if projectWorkspace}
						{@render projectWorkspace()}
					{:else}
						<MainView />
					{/if}
				</main>
				{@render verticalDock(VerticalBarPosition.InlineEnd)}
			</div>
			{@render horizontalDock(HorizontalBarPosition.WindowBlockEnd)}
		</div>
	</DockTarget>
	<DragOverlay dropAnimation={null} modifiers={[pointerPreview]} zIndex={10000}>
		{#if active}
			<div class="drag-preview" data-dock-color={dropColor}>
				<div class="preview-heading">
					<span class="preview-grip">⠿</span><span
						>{active.kind === 'bar' ? 'Move toolbar' : 'Move item'}</span
					>
				</div>
				<strong>{previewLabel}</strong>
				<p class="drop-description">{dropDescription}</p>
				<small>Esc to cancel</small>
			</div>
		{/if}
	</DragOverlay>
</DndContext>
<div class="sr-only" role="status" aria-live="polite">
	{active ? dropDescription : announcement}
</div>

<style>
	.overlay {
		overflow: clip;
		width: 100%;
		height: 100%;
		display: flex;
		flex-direction: column;
		position: relative;
	}
	.main-container {
		min-height: 0;
		min-width: 0;
		flex: 1;
		display: flex;
		position: relative;
	}
	.main {
		min-height: 0;
		min-width: 0;
		flex: 1;
		position: relative;
		display: flex;
		flex-direction: column;
	}

	.vertical-dock {
		display: flex;
		min-height: 0;
	}
	.horizontal-dock {
		flex-shrink: 0;
	}
	@media (prefers-reduced-motion: no-preference) {
		.overlay :global(.dock-gap > .dock-hit) {
			transition: inset 120ms ease-out;
		}
	}
	.drag-preview {
		box-sizing: border-box;
		width: min(280px, calc(100vw - 16px));
		padding: 12px 16px;
		background: Canvas;
		color: CanvasText;
		border: 3px solid var(--dock-accent);
		outline: 2px solid Canvas;
		border-radius: 10px;
		box-shadow:
			0 10px 30px color-mix(in srgb, CanvasText 35%, transparent),
			0 0 0 4px color-mix(in srgb, var(--dock-accent) 30%, transparent);
		pointer-events: none;
	}
	.preview-heading {
		display: flex;
		align-items: center;
		gap: 8px;
		color: CanvasText;
		font-size: 12px;
		font-weight: 700;
		text-transform: uppercase;
		letter-spacing: 0.05em;
	}
	.preview-grip {
		font-size: 20px;
		line-height: 1;
	}
	.drag-preview strong {
		display: block;
		margin-top: 4px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.drop-description {
		margin-top: 8px;
		font-size: 12px;
		line-height: 1.4;
	}
	.drag-preview small {
		display: block;
		margin-top: 8px;
		font-size: 11px;
		line-height: 1.4;
	}
	@media (forced-colors: active) {
		.drag-preview {
			outline: 2px solid CanvasText;
		}
	}
</style>
