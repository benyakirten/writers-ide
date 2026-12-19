<script module lang="ts">
	export type SelectOption = { id: string; label: string; disabled?: boolean };
</script>

<script lang="ts">
	import { tick } from 'svelte';
	import { anchorPopup } from './anchored-popup';
	import { optionHeight, optionWindow, revealOption } from './virtual-options';

	let {
		label,
		options,
		value,
		onValueChange,
		highlightedId,
		readonly = false,
		placeholder,
		emptyLabel,
	}: {
		label: string;
		options: readonly SelectOption[];
		value: string | null;
		onValueChange: (value: string) => void;
		highlightedId?: string;
		readonly?: boolean;
		placeholder: string;
		emptyLabel: string;
	} = $props();

	const id = $props.id();
	const maxHeight = optionHeight * 8;
	let trigger: HTMLDivElement;
	let list: HTMLDivElement | undefined = $state();
	let open = $state(false);
	let activeId = $state<string>();
	let scrollTop = $state(0);
	let viewportHeight = $state(maxHeight);
	let prefix = '';
	let lastType = 0;

	const selected = $derived(options.find((option) => option.id === value));
	const selectedLabel = $derived(selected?.label ?? placeholder);
	const activeIndex = $derived(options.findIndex((option) => option.id === activeId));
	const window = $derived(optionWindow(options.length, scrollTop, viewportHeight));
	const rows = $derived(options.slice(window.start, window.end));
	const activeOption = $derived(
		open && activeIndex >= window.start && activeIndex < window.end
			? `${id}-option-${activeIndex}`
			: undefined,
	);

	function findEnabled(start: number, step: number) {
		for (let index = start; index >= 0 && index < options.length; index += step) {
			if (!options[index].disabled) {
				return index;
			}
		}
		return -1;
	}

	function readViewport() {
		if (list) {
			scrollTop = list.scrollTop;
			viewportHeight = list.clientHeight;
		}
	}

	function activate(index: number) {
		const option = options[index];
		if (!option || option.disabled) {
			return;
		}
		if (list) {
			list.scrollTop = revealOption(index, list.scrollTop, list.clientHeight);
			readViewport();
		}
		activeId = option.id;
	}

	async function show(index: number) {
		open = true;
		await tick();
		if (open) {
			activate(index);
		}
	}

	function initial(step = 1) {
		const selectedIndex = options.findIndex((option) => option === selected && !option.disabled);
		if (selectedIndex >= 0) {
			return selectedIndex;
		}
		return findEnabled(step > 0 ? 0 : options.length - 1, step);
	}

	function close() {
		open = false;
		activeId = undefined;
		scrollTop = 0;
		viewportHeight = maxHeight;
		prefix = '';
	}

	function choose(option: SelectOption | undefined) {
		if (!readonly && option && !option.disabled) {
			close();
			onValueChange(option.id);
		}
	}

	function typeAhead(key: string) {
		const letter = key.toLocaleLowerCase();
		const now = performance.now();
		prefix = now - lastType > 500 || prefix === letter ? letter : prefix + letter;
		lastType = now;
		const start = activeIndex < 0 || prefix.length === 1 ? activeIndex + 1 : activeIndex;
		for (let offset = 0; offset < options.length; offset += 1) {
			const index = (start + offset) % options.length;
			const option = options[index];
			if (!option.disabled && option.label.toLocaleLowerCase().startsWith(prefix)) {
				if (open) {
					activate(index);
				} else {
					void show(index);
				}
				return;
			}
		}
	}

	function keydown(event: KeyboardEvent) {
		if (event.key === 'Tab') {
			close();
			return;
		}
		if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) {
			return;
		}
		switch (event.key) {
			case 'Escape':
				if (!open) {
					return;
				}
				event.stopPropagation();
				close();
				break;
			case 'Enter':
			case ' ':
				if (open) {
					choose(options[activeIndex]);
				} else {
					void show(initial());
				}
				break;
			case 'ArrowDown':
			case 'ArrowUp': {
				const step = event.key === 'ArrowDown' ? 1 : -1;
				if (open) {
					const start = activeIndex >= 0 ? activeIndex + step : step > 0 ? 0 : options.length - 1;
					activate(findEnabled(start, step));
				} else {
					void show(initial(step));
				}
				break;
			}
			case 'Home':
			case 'End': {
				const index =
					event.key === 'Home' ? findEnabled(0, 1) : findEnabled(options.length - 1, -1);
				if (open) {
					activate(index);
				} else {
					void show(index);
				}
				break;
			}
			default:
				if (event.key.length !== 1) {
					return;
				}
				typeAhead(event.key);
		}
		event.preventDefault();
	}

	function toggle() {
		trigger.focus();
		if (open) {
			close();
		} else {
			void show(initial());
		}
	}

	function dismissOutside(event: Event) {
		if (open) {
			const path = event.composedPath();
			if (!path.includes(trigger) && (!list || !path.includes(list))) {
				close();
			}
		}
	}

	$effect(() => {
		if (list) {
			const detach = anchorPopup(list, trigger, maxHeight);
			const observer = new ResizeObserver(readViewport);
			observer.observe(list);
			readViewport();
			return () => {
				observer.disconnect();
				detach();
			};
		}
	});
</script>

<svelte:document onpointerdown={dismissOutside} onfocusin={dismissOutside} />

<span id={`${id}-label`}>{label}</span>
<div
	bind:this={trigger}
	class="trigger"
	role="combobox"
	tabindex="0"
	aria-expanded={open}
	aria-readonly={readonly || undefined}
	aria-haspopup="listbox"
	aria-labelledby={`${id}-label`}
	aria-controls={open ? `${id}-list` : undefined}
	aria-activedescendant={activeOption}
	onkeydown={keydown}
	onclick={toggle}
>
	<span>{selectedLabel}</span>
	<span aria-hidden="true">▾</span>
</div>

{#if open}
	<div
		bind:this={list}
		id={`${id}-list`}
		class="list"
		role="listbox"
		aria-readonly={readonly || undefined}
		aria-labelledby={`${id}-label`}
		onscroll={readViewport}
	>
		{#if options.length === 0}
			<div class="empty" role="option" aria-disabled="true" aria-selected="false">{emptyLabel}</div>
		{:else}
			<div
				class="track"
				role="presentation"
				style:block-size={`${options.length * optionHeight}px`}
			>
				{#each rows as option, offset (option.id)}
					{@const index = window.start + offset}
					<!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus (keyboard focus and activation stay on the combobox) -->
					<div
						id={`${id}-option-${index}`}
						class="option"
						class:active={activeId === option.id}
						class:highlighted={highlightedId === option.id}
						style:inset-block-start={`${index * optionHeight}px`}
						style:block-size={`${optionHeight}px`}
						role="option"
						aria-selected={value === option.id}
						aria-disabled={option.disabled || undefined}
						aria-posinset={index + 1}
						aria-setsize={options.length}
						onmousedown={(event) => event.preventDefault()}
						onclick={() => choose(option)}
					>
						<span>{option.label}</span>
						{#if value === option.id}<span aria-hidden="true">✓</span>{/if}
					</div>
				{/each}
			</div>
		{/if}
	</div>
{/if}

<style>
	.trigger,
	.list {
		box-sizing: border-box;
		border: 1px solid GrayText;
		border-radius: 4px;
		color: CanvasText;
		background: Canvas;
	}
	.trigger {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1em;
		width: fit-content;
		min-width: 12em;
		padding: 4px 8px;
		cursor: pointer;
	}
	.list {
		position: fixed;
		inset: auto;
		margin: 0;
		z-index: 10000;
		min-width: min(12em, calc(100% - 16px));
		overflow: auto;
		overscroll-behavior: contain;
		font: inherit;
	}
	.track {
		position: relative;
	}
	.option,
	.empty {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.5em;
		padding-inline: 8px;
	}
	.option {
		position: absolute;
		inset-inline: 0;
		overflow: hidden;
		box-sizing: border-box;
		cursor: pointer;
	}
	.option span:first-child {
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.option.active,
	.option:hover {
		color: HighlightText;
		background: Highlight;
	}
	.option.highlighted {
		box-shadow: inset 0 0 0 2px currentColor;
	}
	.option[aria-disabled='true'],
	.empty {
		opacity: 0.65;
		cursor: default;
	}
	.empty {
		min-height: 2em;
	}
</style>
