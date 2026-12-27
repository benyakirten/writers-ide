import type { DropdownMenuGroup } from '@writers-ide/components';
import type { SvelteFrontendEntry } from '@writers-ide/plugins/svelte';
import { ProjectPresentationSlot, type ProjectPresentation } from './presentation-slot.svelte';
import type { Chapter } from './project';
import ProjectOutline from './ProjectOutline.svelte';

export type OutlineAction =
	| { kind: 'navigate'; id: string; extend: boolean }
	| { kind: 'add' }
	| { kind: 'move'; id: string; direction: -1 | 1 }
	| { kind: 'move-chapter'; sourceId: string; destinationId: string; placement: 'before' | 'after' }
	| { kind: 'begin-rename'; id: string }
	| { kind: 'rename'; id: string; title: string }
	| { kind: 'cancel-rename' };

export type OutlineProps = {
	projectLoaded: boolean;
	projectMenu: readonly DropdownMenuGroup[];
	chapters: readonly Chapter[];
	currentId?: string;
	locked: boolean;
	organize: boolean;
	canReorder?: boolean;
	canDrag?: boolean;
	canExtendSelection?: boolean;
	organizationLocked?: boolean;
	renaming?: boolean;
	onAction: (action: OutlineAction) => void;
};

export type OutlinePanel = ProjectPresentation<OutlineProps>;

export class ProjectOutlineSlot extends ProjectPresentationSlot<OutlineProps> {}

export function createProjectOutlineFrontendEntry(slot: ProjectOutlineSlot): SvelteFrontendEntry {
	return {
		activate(context) {
			context.own(slot.register(ProjectOutline));
		},
	};
}
