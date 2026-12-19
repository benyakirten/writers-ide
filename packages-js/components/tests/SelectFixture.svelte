<script lang="ts">
	import {
		Combobox,
		Select,
		type SelectOption,
		type PickerOptionContent,
		type PickerChipContent,
	} from '../index';

	let {
		count = 1000,
		initialSelection = 1,
		readonly = false,
		searchable = false,
		multiple = false,
		custom = false,
		disableSecond = false,
	}: {
		count?: number;
		initialSelection?: number;
		readonly?: boolean;
		searchable?: boolean;
		multiple?: boolean;
		custom?: boolean;
		disableSecond?: boolean;
	} = $props();
	let changed = $state<string>();
	let multipleValues = $state<string[]>();
	const options = $derived(
		Array.from({ length: count }, (_, index) => {
			const number = index + 1;
			return {
				id: `project-${number}`,
				label: `Project ${number}`,
				disabled: disableSecond && number === 2,
			};
		}),
	);
	const Control = $derived(searchable ? Combobox : Select);
	const value = $derived(changed ?? (initialSelection > 0 ? `project-${initialSelection}` : null));
	const values = $derived(multipleValues ?? (value === null ? [] : [value]));
	const settings = {
		label: 'Project',
		placeholder: 'Choose a project',
		emptyLabel: 'No projects',
		highlightedId: 'project-3',
	};

	function removeLabel(option: SelectOption) {
		return `Remove ${option.label}`;
	}
</script>

{#snippet optionContent({ option, highlighted }: PickerOptionContent)}
	<strong>{option.label}</strong>{#if highlighted}<span> (featured)</span>{/if}
{/snippet}
{#snippet chipContent({ option }: PickerChipContent)}<strong>{option.label}</strong>{/snippet}
{#snippet emptyContent({ label }: { label: string; query: string })}<em>{label} match</em>{/snippet}
{#snippet selectedContent({ option }: { option: SelectOption })}<strong>{option.label}</strong
	>{/snippet}

<input aria-label="Previous field" />
{#if multiple}
	<Control
		{...settings}
		multiple
		{options}
		value={values}
		{readonly}
		{removeLabel}
		optionContent={custom ? optionContent : undefined}
		chipContent={custom ? chipContent : undefined}
		emptyContent={custom ? emptyContent : undefined}
		onValueChange={(ids) => (multipleValues = ids)}
	/>
{:else}
	<Control
		{...settings}
		{options}
		{value}
		{readonly}
		optionContent={custom ? optionContent : undefined}
		selectedContent={custom ? selectedContent : undefined}
		emptyContent={custom ? emptyContent : undefined}
		onValueChange={(id) => (changed = id)}
	/>
{/if}
<input aria-label="Next field" />
<p>Selection: {multiple ? values.join(', ') || 'none' : (value ?? 'none')}</p>
