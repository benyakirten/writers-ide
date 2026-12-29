import type { Snippet } from 'svelte';

export type ProjectSettingsContent = {
	general: Snippet;
	plugins: Snippet;
};

/** One workspace can supply project controls to the app-owned settings dialog. */
export class WorkspaceSettingsSlot {
	#content = $state.raw<ProjectSettingsContent>();

	get content(): ProjectSettingsContent | undefined {
		return this.#content;
	}

	connect(content: ProjectSettingsContent): () => void {
		if (this.#content) {
			throw new Error('Settings already has a project workspace');
		}
		this.#content = content;
		return () => {
			if (this.#content === content) {
				this.#content = undefined;
			}
		};
	}
}
