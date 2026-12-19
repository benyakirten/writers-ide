<script lang="ts">
	import type { PickerProps, SelectOption } from './picker-types';
	import { tick } from 'svelte';
	import { anchorPopup } from './anchored-popup';
	import { optionHeight, optionWindow, revealOption } from './virtual-options';

	let props: PickerProps & { searchable?: boolean } = $props();
	const {
		label,
		options,
		highlightedId,
		readonly = false,
		placeholder,
		emptyLabel,
		searchable = false,
		optionContent,
		emptyContent,
	} = $derived(props);

	const id = $props.id();
	const maxHeight = optionHeight * 8;
	let trigger = $state<HTMLDivElement | HTMLInputElement>();
	let root: HTMLDivElement;
	let chips = $state<HTMLDivElement>();
	let query = $state('');
	let list: HTMLDivElement | undefined = $state();
	let open = $state(false);
	let triggerFocused = $state(false);
	let activeId = $state<string>();
	let mountedActiveOption = $state<string>();
	let scrollTop = $state(0);
	let viewportHeight = $state(maxHeight);
	let prefix = '';
	let lastType = 0;

	const selection = $derived(
		props.multiple ? new Set(props.value) : new Set(props.value === null ? [] : [props.value]),
	);
	const selected = $derived(options.find((option) => selection.has(option.id)));
	const chipsInOrder = $derived.by(() => {
		if (!props.multiple || props.value.length === 0) {
			return [];
		}
		const byId = new Map<string, SelectOption>();
		for (const option of options) {
			if (selection.has(option.id)) {
				byId.set(option.id, option);
			}
		}
		const result: SelectOption[] = [];
		for (const id of selection) {
			const option = byId.get(id);
			if (option) {
				result.push(option);
			}
		}
		return result;
	});
	const selectedLabel = $derived(selected?.label ?? placeholder);
	const normalizedQuery = $derived(query.trim().toLocaleLowerCase());
	const matches = $derived(
		searchable && !readonly && normalizedQuery
			? options.filter((option) => option.label.toLocaleLowerCase().includes(normalizedQuery))
			: options,
	);
	const activeIndex = $derived(matches.findIndex((option) => option.id === activeId));
	const window = $derived(optionWindow(matches.length, scrollTop, viewportHeight));
	const rows = $derived(matches.slice(window.start, window.end));
	const activeCandidate = $derived(
		open &&
			triggerFocused &&
			activeId !== undefined &&
			activeIndex >= window.start &&
			activeIndex < window.end
			? optionElementId(activeId)
			: undefined,
	);
	const activeOption = $derived(
		activeCandidate === mountedActiveOption ? activeCandidate : undefined,
	);

	function optionElementId(optionId: string) {
		const codePoints = Array.from(optionId, (character) => character.codePointAt(0)!.toString(16));
		return `${id}-option-${codePoints.join('-')}`;
	}

	function findEnabled(start: number, step: number) {
		for (let index = start; index >= 0 && index < matches.length; index += step) {
			if (!matches[index].disabled) {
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
		const option = matches[index];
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
		const selectedIndex = matches.findIndex((option) => option === selected && !option.disabled);
		if (selectedIndex >= 0) {
			return selectedIndex;
		}
		return findEnabled(step > 0 ? 0 : matches.length - 1, step);
	}

	function close() {
		open = false;
		query = '';
		activeId = undefined;
		scrollTop = 0;
		viewportHeight = maxHeight;
		prefix = '';
	}

	function focusTrigger(event: FocusEvent) {
		triggerFocused = true;
		if (!open && !readonly && event.currentTarget instanceof HTMLInputElement) {
			event.currentTarget.select();
		}
	}

	function choose(option: SelectOption | undefined) {
		if (readonly || !option || option.disabled) {
			return;
		}
		trigger?.focus();
		if (props.multiple) {
			const next = selection.has(option.id)
				? props.value.filter((value) => value !== option.id)
				: [...props.value, option.id];
			props.onValueChange(next);
			return;
		}
		close();
		props.onValueChange(option.id);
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

	function search(event: Event & { currentTarget: HTMLInputElement }) {
		if (readonly) {
			return;
		}
		query = event.currentTarget.value;
		activeId = undefined;
		if (list) {
			list.scrollTop = 0;
		}
		scrollTop = 0;
		open = true;
	}

	function focusChip(index: number) {
		const button = chips?.querySelectorAll<HTMLButtonElement>('button')[index];
		if (button) {
			button.focus();
		} else {
			trigger?.focus();
		}
	}

	async function removeChip(option: SelectOption, index: number) {
		if (!props.multiple || readonly) {
			return;
		}
		const next = props.value.filter((value) => value !== option.id);
		props.onValueChange(next);
		await tick();
		focusChip(index);
	}

	function chipKey(event: KeyboardEvent, option: SelectOption, index: number) {
		if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) {
			return;
		}
		if (event.key === 'Tab') {
			close();
			trigger?.focus();
			return;
		}
		switch (event.key) {
			case 'ArrowLeft':
				focusChip(Math.max(0, index - 1));
				break;
			case 'ArrowRight':
				focusChip(index + 1);
				break;
			case 'Backspace':
			case 'Delete':
				void removeChip(option, index);
				break;
			case 'Escape':
				close();
				trigger?.focus();
				event.stopPropagation();
				break;
			default:
				return;
		}
		event.preventDefault();
	}

	function keydown(event: KeyboardEvent) {
		if (event.key === 'Tab') {
			close();
			return;
		}
		if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) {
			return;
		}
		if (props.multiple && chipsInOrder.length > 0 && event.key === 'ArrowLeft' && !event.shiftKey) {
			const target = event.currentTarget;
			if (
				!(target instanceof HTMLInputElement) ||
				(target.selectionStart === 0 && target.selectionEnd === 0)
			) {
				event.preventDefault();
				focusChip(chipsInOrder.length - 1);
				return;
			}
		}
		if (
			searchable &&
			event.key !== 'Escape' &&
			event.key !== 'Enter' &&
			event.key !== 'ArrowDown' &&
			event.key !== 'ArrowUp'
		) {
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
					choose(matches[activeIndex]);
				} else {
					void show(initial());
				}
				break;
			case 'ArrowDown':
			case 'ArrowUp': {
				const step = event.key === 'ArrowDown' ? 1 : -1;
				if (open) {
					const start = activeIndex >= 0 ? activeIndex + step : step > 0 ? 0 : matches.length - 1;
					activate(findEnabled(start, step));
				} else {
					void show(initial(step));
				}
				break;
			}
			case 'Home':
			case 'End': {
				const index =
					event.key === 'Home' ? findEnabled(0, 1) : findEnabled(matches.length - 1, -1);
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
		trigger?.focus();
		if (open) {
			close();
		} else {
			void show(initial());
		}
	}

	function dismissOutside(event: Event) {
		if (open) {
			const path = event.composedPath();
			if (!path.includes(root) && (!list || !path.includes(list))) {
				close();
			}
		}
	}

	$effect(() => {
		if (open && list && trigger) {
			const detach = anchorPopup(list, props.multiple ? root : trigger, maxHeight, true);
			const observer = new ResizeObserver(readViewport);
			observer.observe(list);
			readViewport();
			return () => {
				observer.disconnect();
				detach();
			};
		}
	});

	$effect(() => {
		// Publish focus only after the virtual row exists in the controlled listbox.
		const row = activeCandidate && list?.ownerDocument.getElementById(activeCandidate);
		mountedActiveOption = row && list?.contains(row) ? activeCandidate : undefined;
	});
</script>

<svelte:document onpointerdown={dismissOutside} onfocusin={dismissOutside} />

<span id={`${id}-label`}>{label}</span>
{#if props.multiple && chipsInOrder.length > 0}
	<span id={`${id}-summary`} hidden>{chipsInOrder.map((option) => option.label).join(', ')}</span>
{/if}
<div class="picker" class:multiple={props.multiple} bind:this={root}>
	{#if props.multiple && chipsInOrder.length > 0}
		<div class="chips" bind:this={chips}>
			{#each chipsInOrder as option, index (option.id)}
				<button
					type="button"
					class="chip"
					tabindex="-1"
					aria-label={readonly ? option.label : props.removeLabel(option)}
					aria-disabled={readonly || undefined}
					onclick={() => void removeChip(option, index)}
					onkeydown={(event) => chipKey(event, option, index)}
				>
					{#if props.chipContent}{@render props.chipContent({
							option,
							readonly,
						})}{:else}{option.label}{/if}
					{#if !readonly}<span aria-hidden="true">×</span>{/if}
				</button>
			{/each}
		</div>
	{/if}
	{#if searchable}
		<input
			bind:this={trigger}
			class="trigger search"
			type="text"
			role="combobox"
			{readonly}
			autocomplete="off"
			value={open && !readonly ? query : props.multiple ? '' : (selected?.label ?? '')}
			placeholder={open && !readonly && !props.multiple ? selectedLabel : placeholder}
			aria-autocomplete={readonly ? 'none' : 'list'}
			aria-expanded={open}
			aria-readonly={readonly || undefined}
			aria-labelledby={`${id}-label`}
			aria-describedby={props.multiple && chipsInOrder.length > 0 ? `${id}-summary` : undefined}
			aria-controls={`${id}-list`}
			aria-activedescendant={activeOption}
			oninput={search}
			onkeydown={keydown}
			onfocus={focusTrigger}
			onblur={() => (triggerFocused = false)}
			onclick={() => {
				if (!open) {
					void show(initial());
				}
			}}
		/>
	{:else}
		<div
			bind:this={trigger}
			class="trigger"
			role="combobox"
			tabindex="0"
			aria-expanded={open}
			aria-readonly={readonly || undefined}
			aria-haspopup="listbox"
			aria-labelledby={`${id}-label`}
			aria-describedby={props.multiple && chipsInOrder.length > 0 ? `${id}-summary` : undefined}
			aria-controls={`${id}-list`}
			aria-activedescendant={activeOption}
			onkeydown={keydown}
			onclick={toggle}
			onfocus={focusTrigger}
			onblur={() => (triggerFocused = false)}
		>
			<span
				>{#if !props.multiple && selected && props.selectedContent}{@render props.selectedContent({
						option: selected,
					})}{:else}{props.multiple ? placeholder : selectedLabel}{/if}</span
			>
			<span aria-hidden="true">▾</span>
		</div>
	{/if}

	<div
		hidden={!open}
		bind:this={list}
		id={`${id}-list`}
		class="list"
		role="listbox"
		aria-multiselectable={props.multiple || undefined}
		aria-readonly={readonly || undefined}
		aria-labelledby={`${id}-label`}
		onscroll={readViewport}
	>
		{#if open}
			{#if matches.length === 0}
				<div class="empty" role="option" aria-disabled="true" aria-selected="false">
					{#if emptyContent}{@render emptyContent({
							label: emptyLabel,
							query,
						})}{:else}{emptyLabel}{/if}
				</div>
			{:else}
				<div
					class="track"
					role="presentation"
					style:block-size={`${matches.length * optionHeight}px`}
				>
					{#each rows as option, offset (option.id)}
						{@const index = window.start + offset}
						<!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus (keyboard focus and activation stay on the combobox) -->
						<div
							id={optionElementId(option.id)}
							class="option"
							class:active={activeId === option.id}
							class:highlighted={highlightedId === option.id}
							style:inset-block-start={`${index * optionHeight}px`}
							style:block-size={`${optionHeight}px`}
							role="option"
							aria-selected={selection.has(option.id)}
							aria-disabled={option.disabled || undefined}
							aria-posinset={index + 1}
							aria-setsize={matches.length}
							onmousedown={(event) => event.preventDefault()}
							onclick={() => choose(option)}
						>
							<span
								>{#if optionContent}{@render optionContent({
										option,
										selected: selection.has(option.id),
										active: activeId === option.id,
										highlighted: highlightedId === option.id,
									})}{:else}{option.label}{/if}</span
							>
							{#if selection.has(option.id)}<span aria-hidden="true">✓</span>{/if}
						</div>
					{/each}
				</div>
			{/if}
		{/if}
	</div>
</div>

<style>
	.picker.multiple,
	.chips {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px;
	}
	.picker.multiple {
		width: fit-content;
		padding: 3px;
		border: 1px solid GrayText;
		border-radius: 4px;
		background: Canvas;
	}
	.multiple .trigger {
		border-color: transparent;
	}
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 0.35em;
		border: 1px solid GrayText;
		border-radius: 4px;
		padding: 2px 6px;
		font: inherit;
		background: Canvas;
		color: CanvasText;
		cursor: pointer;
	}
	.chip[aria-disabled='true'] {
		cursor: default;
	}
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
	.search {
		font: inherit;
		cursor: text;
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
		color: #fff;
		background: #1e40af;
	}
	@media (forced-colors: active) {
		.option.active,
		.option:hover {
			forced-color-adjust: none;
			color: HighlightText;
			background: Highlight;
		}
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
