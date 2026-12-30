<script lang="ts" module>
	export type MoveDetails = {
		up: boolean | null;
		down: boolean | null;
		left: boolean | null;
		right: boolean | null;
	};
</script>

<script lang="ts">
	import { onMount } from 'svelte';
	import { Icon } from '@steeze-ui/svelte-icon';
	import { DotsThree } from '@steeze-ui/phosphor-icons';

	import * as m from '$lib/paraglide/messages';

	import type { BarTransferLocation } from '../state/docking/bar-transfer-handler.svelte';
	import { HorizontalBarPosition } from '../state/docking/horizontal-bar-state.svelte';
	import { VerticalBarPosition } from '../state/docking/vertical-bar-state.svelte';
	import { DropdownMenu, type DropdownMenuGroup } from '@writers-ide/components';
	import Shortcuts from '$lib/services/shortcuts.svelte';
	import TooltipManager from '$lib/services/tooltip.svelte';

	let {
		onrelocate,
		onmove,
		moveDetails,
		position,
	}: {
		onrelocate: (to: BarTransferLocation) => void;
		onmove: (direction: 'up' | 'down' | 'left' | 'right') => void;
		moveDetails: MoveDetails;
		position: BarTransferLocation;
	} = $props();

	let open = $state(false);

	const locations = [
		[HorizontalBarPosition.WindowBlockStart, m.window_block_start, 'move-bar-block-start'],
		[HorizontalBarPosition.WindowBlockEnd, m.window_block_end, 'move-bar-block-end'],
		[VerticalBarPosition.InlineStart, m.window_inline_start, 'move-bar-inline-start'],
		[VerticalBarPosition.InlineEnd, m.window_inline_end, 'move-bar-inline-end'],
		['floating', m.window_floating, 'move-bar-floating'],
	] as const;
	const directions = [
		['up', m.move_up, 'move-bar-up'],
		['down', m.move_down, 'move-bar-down'],
		['left', m.move_left, 'move-bar-left'],
		['right', m.move_right, 'move-bar-right'],
	] as const;

	const groups: DropdownMenuGroup[] = $derived.by(() => {
		const placements = locations.map(([id, label, command]) => ({
			id,
			label: label(),
			shortcut: Shortcuts.commandsToDisplayedShortcuts[command],
			checked: position === id,
			onselect: () => onrelocate(id),
		}));
		const available = directions.filter(([direction]) => moveDetails[direction] !== null);
		const moves = available.map(([id, label, command]) => ({
			id,
			label: label(),
			shortcut: Shortcuts.commandsToDisplayedShortcuts[command],
			disabled: !moveDetails[id],
			onselect: () => onmove(id),
		}));
		const result: DropdownMenuGroup[] = [{ label: m.position_item(), items: placements }];
		if (moves.length > 0) {
			result.push({ items: moves });
		}
		return result;
	});

	onMount(() => {
		// TODO: Figure out to determine if what bar the keydown is relevant to - maybe track last interacted bar?
		const unsub = Shortcuts.on({
			'move-bar-up': () => open && onmove('up'),
			'move-bar-down': () => open && onmove('down'),
			'move-bar-left': () => open && onmove('left'),
			'move-bar-right': () => open && onmove('right'),
			'move-bar-inline-start': () => open && onrelocate(VerticalBarPosition.InlineStart),
			'move-bar-inline-end': () => open && onrelocate(VerticalBarPosition.InlineEnd),
			'move-bar-block-start': () => open && onrelocate(HorizontalBarPosition.WindowBlockStart),
			'move-bar-block-end': () => open && onrelocate(HorizontalBarPosition.WindowBlockEnd),
			'move-bar-floating': () => open && onrelocate('floating'),
		});
		return unsub;
	});
</script>

<DropdownMenu
	label={m.position_item()}
	{groups}
	bind:open
	tooltip={{ text: m.position_item(), direction: 'vertical', manager: TooltipManager }}
>
	{#snippet triggerContent()}
		<Icon src={DotsThree} size="16px" />
	{/snippet}
</DropdownMenu>
