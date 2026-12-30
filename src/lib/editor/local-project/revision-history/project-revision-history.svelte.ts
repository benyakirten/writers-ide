import { defineSveltePresentation, type SvelteFrontendEntry } from '@writers-ide/plugins/svelte';
import { BUNDLED_REVISION_HISTORY_TOOLBAR } from '../../../plugins/bundled/bundled-identities';
import ProjectRevisionHistoryToolbar from './ProjectRevisionHistoryToolbar.svelte';
import type { HistoryRevision } from '../project';

export type ProjectRevisionHistoryProps = {
	current: string;
	published: string;
	revisions: readonly HistoryRevision[];
	locked: boolean;
	error: string;
	onToggle: (open: boolean) => void;
	onRefresh: () => void;
	onVisit: (commit: string) => void;
	onPreview: (commit: string) => void;
};

export class ProjectRevisionHistorySlot {
	#read = $state.raw<() => ProjectRevisionHistoryProps | undefined>();

	get props(): ProjectRevisionHistoryProps | undefined {
		return this.#read?.();
	}

	connect(read: () => ProjectRevisionHistoryProps | undefined): () => void {
		if (this.#read) {
			throw new Error('Revision History already has a workspace');
		}
		this.#read = read;
		return () => {
			if (this.#read === read) {
				this.#read = undefined;
			}
		};
	}
}

export function createProjectRevisionHistoryEntry(
	slot: ProjectRevisionHistorySlot,
): SvelteFrontendEntry {
	return {
		activate(context) {
			const presentation = defineSveltePresentation(ProjectRevisionHistoryToolbar, { slot });
			context.contributions.toolbar({
				id: BUNDLED_REVISION_HISTORY_TOOLBAR,
				name: 'Revision History',
				horizontal: { presentation, size: 3 },
				vertical: { presentation, size: 3 },
			});
		},
	};
}
