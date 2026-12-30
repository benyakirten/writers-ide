import type { SvelteFrontendEntry } from '@writers-ide/plugins/svelte';
import ProjectFileUpdateScheduler from './ProjectFileUpdateScheduler.svelte';
import { ProjectPresentationSlot } from '../presentation-slot.svelte';

export type ProjectFileUpdateProps = {
	requestUpdate: () => void;
};

export class ProjectFileUpdateSlot extends ProjectPresentationSlot<ProjectFileUpdateProps> {}

export function createProjectFileUpdateFrontendEntry(
	slot: ProjectFileUpdateSlot,
): SvelteFrontendEntry {
	return {
		activate(context) {
			context.own(slot.register(ProjectFileUpdateScheduler));
		},
	};
}
