<script lang="ts">
	import { Select } from '../index';

	let {
		count = 1000,
		initialSelection = 1,
		readonly = false,
	}: { count?: number; initialSelection?: number; readonly?: boolean } = $props();
	let changed = $state<string>();
	const options = $derived(
		Array.from({ length: count }, (_, index) => {
			const number = index + 1;
			return { id: `project-${number}`, label: `Project ${number}`, disabled: number === 2 };
		}),
	);
	const value = $derived(changed ?? (initialSelection > 0 ? `project-${initialSelection}` : null));
</script>

<Select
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
