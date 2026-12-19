<script lang="ts">
	import { Combobox, Select } from '../index';

	let {
		count = 1000,
		initialSelection = 1,
		readonly = false,
		searchable = false,
	}: {
		count?: number;
		initialSelection?: number;
		readonly?: boolean;
		searchable?: boolean;
	} = $props();
	let changed = $state<string>();
	const options = $derived(
		Array.from({ length: count }, (_, index) => {
			const number = index + 1;
			return { id: `project-${number}`, label: `Project ${number}`, disabled: number === 2 };
		}),
	);
	const Control = $derived(searchable ? Combobox : Select);
	const value = $derived(changed ?? (initialSelection > 0 ? `project-${initialSelection}` : null));
</script>

<Control
	label="Project"
	{options}
	{value}
	{readonly}
	placeholder="Choose a project"
	emptyLabel="No projects"
	highlightedId="project-3"
	onValueChange={(id) => (changed = id)}
/>
<input aria-label="Next field" />
<p>Selection: {value ?? 'none'}</p>
