<script lang="ts">
	import { DropdownMenu, type DropdownMenuGroup } from '../index';

	let { atBottom = false }: { atBottom?: boolean } = $props();
	let value = $state('top');
	let count = $state(0);
	const groups: DropdownMenuGroup[] = $derived([
		{
			label: 'Position',
			items: [
				{ id: 'top', label: 'Top', checked: value === 'top', onselect: () => (value = 'top') },
				{
					id: 'bottom',
					label: 'Bottom',
					checked: value === 'bottom',
					onselect: () => (value = 'bottom'),
				},
			],
		},
		{
			items: [
				{
					id: 'move',
					label: 'Move',
					shortcut: 'Alt+M',
					onselect: () => {
						count += 1;
					},
				},
				{
					id: 'locked',
					label: 'Locked',
					disabled: true,
					onselect: () => {
						count += 100;
					},
				},
			],
		},
	]);
</script>

<div class:atBottom>
	<DropdownMenu label="Bar settings" {groups} highlightedId="bottom" />
	<input aria-label="Next control" />
	<p>Current position: {value}</p>
	<p>Move count: {count}</p>
</div>

<style>
	.atBottom {
		position: fixed;
		bottom: 0;
		right: 0;
		transform: translateX(0);
	}
</style>
