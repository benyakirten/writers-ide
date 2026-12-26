<script lang="ts">
	import type { DropdownMenuGroup, Entry } from './dropdown-menu-types';
	import { tick, type Snippet } from 'svelte';
	import { anchorPopup } from '../anchored-popup';
	import Tooltip from '../Tooltip/Tooltip.svelte';
	import type { TooltipData, TooltipState } from '../Tooltip/tooltip-state.svelte';

	let {
		label,
		groups,
		open = $bindable(false),
		highlightedId,
		triggerContent,
		itemContent,
		tooltip,
	}: {
		label: string;
		groups: readonly DropdownMenuGroup[];
		open?: boolean;
		highlightedId?: string;
		triggerContent?: Snippet;
		itemContent?: Snippet<[Entry]>;
		tooltip?: {
			text: TooltipData['data'];
			direction: TooltipData['calibrateFor'];
			manager?: TooltipState;
		};
	} = $props();

	const id = $props.id();
	let trigger = $state<HTMLButtonElement>();
	let popup: HTMLDivElement | undefined = $state();
	let prefix = '';
	let lastType = 0;

	function buttons() {
		return Array.from(popup?.querySelectorAll<HTMLButtonElement>('button[data-menu-item]') ?? []);
	}

	async function show(last = false) {
		open = true;
		await tick();
		const items = buttons();
		const next = last ? items.at(-1) : items[0];
		(next ?? popup)?.focus();
	}

	function close(restoreFocus: boolean) {
		open = false;
		prefix = '';
		if (restoreFocus) {
			trigger?.focus();
		}
	}

	function select(item: Entry) {
		if (!item.disabled) {
			close(true);
			item.onselect();
		}
	}

	function focusFromPointer(event: PointerEvent & { currentTarget: HTMLButtonElement }): void {
		const item = event.currentTarget;
		if (event.pointerType !== 'touch' && !item.matches(':focus')) {
			prefix = '';
			item.focus({ preventScroll: true });
		}
	}

	function triggerKey(event: KeyboardEvent) {
		if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
			return;
		}
		if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
			event.preventDefault();
			void show(event.key === 'ArrowUp');
		}
	}

	function menuKey(event: KeyboardEvent) {
		if (event.key === 'Escape') {
			event.preventDefault();
			event.stopPropagation();
			close(true);
			return;
		}
		if (event.key === 'Tab') {
			close(true);
			return;
		}
		if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
			return;
		}
		const items = buttons();
		if (items.length === 0) {
			return;
		}
		const index = items.findIndex((item) => item === event.target);
		let next: HTMLButtonElement | undefined;
		switch (event.key) {
			case 'ArrowDown':
				next = items[(index + 1) % items.length];
				break;
			case 'ArrowUp':
				next = index <= 0 ? items.at(-1) : items[index - 1];
				break;
			case 'Home':
				next = items[0];
				break;
			case 'End':
				next = items.at(-1);
				break;
			default: {
				if (event.key.length !== 1 || event.key === ' ') {
					return;
				}
				const key = event.key.toLocaleLowerCase();
				const now = performance.now();
				prefix = now - lastType > 500 || prefix === key ? key : prefix + key;
				lastType = now;
				const ordered = [...items.slice(index + 1), ...items.slice(0, index + 1)];
				next = ordered.find((item) => item.dataset.label?.toLocaleLowerCase().startsWith(prefix));
			}
		}
		event.preventDefault();
		next?.focus();
	}

	function dismissOutside(event: Event) {
		if (!open) {
			return;
		}
		const path = event.composedPath();
		if ((!trigger || !path.includes(trigger)) && (!popup || !path.includes(popup))) {
			close(false);
		}
	}

	$effect(() => {
		if (popup && trigger) {
			return anchorPopup(popup, trigger);
		}
	});
</script>

<svelte:document onpointerdown={dismissOutside} onfocusin={dismissOutside} />

{#snippet menuButton()}
	<button
		type="button"
		bind:this={trigger}
		id={`${id}-trigger`}
		class="trigger"
		aria-label={label}
		aria-haspopup="menu"
		aria-expanded={open}
		aria-controls={open ? id : undefined}
		onclick={() => (open ? close(true) : void show())}
		onkeydown={triggerKey}
	>
		{#if triggerContent}{@render triggerContent()}{:else}{label}{/if}
	</button>
{/snippet}

{#if tooltip}
	<Tooltip
		manager={tooltip.manager}
		target={trigger}
		tooltip={tooltip.text}
		calibrateFor={tooltip.direction}
		disabled={open}
	>
		{@render menuButton()}
	</Tooltip>
{:else}
	{@render menuButton()}
{/if}

{#if open}
	<div
		bind:this={popup}
		{id}
		class="popup"
		role="menu"
		aria-labelledby={`${id}-trigger`}
		tabindex="-1"
		onkeydown={menuKey}
	>
		{#each groups as group, index}
			{#if index > 0}<div class="separator" role="separator"></div>{/if}
			<div role="group" aria-label={group.label}>
				{#if group.label}<div class="label" aria-hidden="true">{group.label}</div>{/if}
				{#each group.items as item (item.id)}
					<button
						type="button"
						role={item.checked === undefined ? 'menuitem' : 'menuitemradio'}
						tabindex="-1"
						aria-label={itemContent ? item.label : undefined}
						aria-checked={item.checked}
						aria-disabled={item.disabled || undefined}
						data-menu-item
						data-label={item.label}
						class:highlighted={item.id === highlightedId}
						onpointermove={focusFromPointer}
						onclick={() => select(item)}
					>
						{#if item.checked !== undefined}<span aria-hidden="true" class="mark"
								>{item.checked ? '✓' : ''}</span
							>{/if}
						{#if itemContent}{@render itemContent(item)}{:else}<span>{item.label}</span>{/if}
						{#if item.shortcut}<span class="shortcut" aria-hidden="true">{item.shortcut}</span>{/if}
					</button>
				{/each}
			</div>
		{/each}
	</div>
{/if}

<style>
	.trigger {
		display: inline-flex;
		align-items: center;
		font: inherit;
		color: inherit;
		border: 0;
		background: transparent;
		cursor: pointer;
	}
	.popup {
		position: fixed;
		inset: auto;
		margin: 0;
		z-index: 10000;
		box-sizing: border-box;
		min-width: min(14rem, calc(100% - 16px));
		overflow: auto;
		padding: 4px;
		border: 1px solid var(--menu-border, GrayText);
		border-radius: 5px;
		background: var(--menu-background, Canvas);
		color: var(--menu-color, CanvasText);
		font: inherit;
		font-size: 0.875rem;
		box-shadow: 0 4px 12px #0003;
	}
	.popup button {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		padding: 5px 8px;
		border: 0;
		border-radius: 3px;
		color: inherit;
		background: transparent;
		text-align: start;
		font: inherit;
	}
	.popup button:focus {
		background: var(--menu-active-background, #1e40af);
		color: var(--menu-active-color, #fff);
	}
	@media (forced-colors: active) {
		.popup button:focus {
			forced-color-adjust: none;
			background: Highlight;
			color: HighlightText;
		}
	}
	.popup button.highlighted {
		box-shadow: inset 0 0 0 2px currentColor;
	}
	.popup button[aria-disabled='true']:not(:focus) {
		opacity: 0.6;
	}
	.mark {
		inline-size: 1em;
	}
	.shortcut {
		margin-inline-start: auto;
		font-size: 0.8em;
	}
	.label {
		padding: 5px 8px;
		font-weight: 600;
	}
	.separator {
		border-block-start: 1px solid var(--menu-border, GrayText);
		margin: 4px 0;
	}
</style>
