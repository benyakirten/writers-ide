import type { DropdownMenuGroup } from '@writers-ide/components';
import { defineSveltePresentation, type SvelteFrontendEntry } from '@writers-ide/plugins/svelte';
import { BUNDLED_PROJECT_OUTLINE_TOOLBAR } from '../../../plugins/bundled/bundled-identities';
import { ProjectPresentationSlot, type ProjectPresentation } from '../presentation-slot.svelte';
import type { Chapter } from '../project';
import ProjectOutline from './ProjectOutline.svelte';
import ProjectOutlineToolbar from './ProjectOutlineToolbar.svelte';

export type OutlineAction =
	| { kind: 'navigate'; id: string; extend: boolean }
	| { kind: 'add' }
	| { kind: 'move'; id: string; direction: -1 | 1 }
	| { kind: 'move-chapter'; sourceId: string; destinationId: string; placement: 'before' | 'after' }
	| { kind: 'begin-rename'; id: string }
	| { kind: 'rename'; id: string; title: string }
	| { kind: 'cancel-rename' };

export type OutlinePosition = { chapterId: string; percent: number };

export type OutlineProps = {
	projectLoaded: boolean;
	projectTitle?: string;
	position?: OutlinePosition;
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

export type OutlinePanelProps = OutlineProps & { renameDraft: { title: string } };
export type OutlinePanel = ProjectPresentation<OutlinePanelProps>;

class RenameDraft {
	title = $state('');
}

export class ProjectOutlineSlot extends ProjectPresentationSlot<OutlinePanelProps> {
	readonly renameDraft = new RenameDraft();
	#read = $state.raw<(() => OutlineProps) | undefined>();

	get props(): OutlineProps | undefined {
		return this.#read?.();
	}

	connect(read: () => OutlineProps): () => void {
		if (this.#read) {
			throw new Error('Project Outline already has a workspace');
		}
		this.#read = read;
		return () => {
			if (this.#read === read) {
				this.#read = undefined;
			}
		};
	}
}

export function createProjectOutlineFrontendEntry(slot: ProjectOutlineSlot): SvelteFrontendEntry {
	return {
		activate(context) {
			context.own(slot.register(ProjectOutline));
			const presentation = defineSveltePresentation(ProjectOutlineToolbar, { slot });
			context.contributions.toolbar({
				id: BUNDLED_PROJECT_OUTLINE_TOOLBAR,
				name: 'Project Outline',
				horizontal: { presentation, size: 3 },
				vertical: { presentation, size: 3 },
			});
		},
	};
}
