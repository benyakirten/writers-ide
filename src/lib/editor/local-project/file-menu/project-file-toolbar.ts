import type { DropdownMenuGroup } from '@writers-ide/components';
import { defineSveltePresentation } from '@writers-ide/plugins/svelte';
import Registry from '../../state/docking/bar-item-registry.svelte';
import TransferHandler from '../../state/docking/bar-transfer-handler.svelte';
import FloaterBarState from '../../state/docking/floater-state.svelte';
import HorizontalBarState, {
	HorizontalBarPosition,
} from '../../state/docking/horizontal-bar-state.svelte';
import VerticalBarState, {
	VerticalBarPosition,
} from '../../state/docking/vertical-bar-state.svelte';
import ProjectFileMenu from './ProjectFileMenu.svelte';

const top = HorizontalBarPosition.WindowBlockStart;

function placements() {
	return [
		...Object.values(HorizontalBarPosition).flatMap((location) =>
			HorizontalBarState.bars(location).map((bar) => ({
				location,
				bar,
				visible: HorizontalBarState.height(bar, location) > 0,
			})),
		),
		...Object.values(VerticalBarPosition).flatMap((location) =>
			VerticalBarState.bars(location).map((bar) => ({
				location,
				bar,
				visible: VerticalBarState.width(bar) > 0,
			})),
		),
		...FloaterBarState.bars.map((bar) => ({
			location: 'floating' as const,
			bar,
			visible: !bar.minimized,
		})),
	];
}

export function mountProjectFileToolbar(getGroups: () => DropdownMenuGroup[]) {
	const plugin = defineSveltePresentation(ProjectFileMenu, { getGroups });
	const section = { plugin, size: 1 } as const;
	const [id, deregister] = Registry.register({
		title: 'File',
		horizontal: section,
		vertical: section,
	});

	function removePlacements(): void {
		for (const { location, bar } of placements()) {
			if (bar.data.ids.includes(id)) {
				TransferHandler.remove(location, bar.id, id);
			}
		}
	}

	function restore(): void {
		removePlacements();
		const bar = HorizontalBarState.add({}, top, 0);
		TransferHandler.append(top, bar.id, id);
	}

	restore();
	return {
		get visible() {
			return placements().some(({ bar, visible }) => visible && bar.data.ids.includes(id));
		},
		restore,
		dispose() {
			removePlacements();
			deregister();
		},
	};
}
