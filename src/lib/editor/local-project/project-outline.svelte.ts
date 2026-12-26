import type { SvelteFrontendEntry } from '@writers-ide/plugins/svelte';
import type { Component } from 'svelte';
import type { Chapter } from './project';
import ProjectOutline from './ProjectOutline.svelte';

export type OutlineAction =
	| { kind: 'navigate'; id: string; extend: boolean }
	| { kind: 'add' }
	| { kind: 'move'; id: string; direction: -1 | 1 }
	| { kind: 'begin-rename'; id: string }
	| { kind: 'rename'; id: string; title: string }
	| { kind: 'cancel-rename' };

export type OutlineProps = {
	chapters: readonly Chapter[];
	currentId?: string;
	locked: boolean;
	organize: boolean;
	renaming?: boolean;
	onAction: (action: OutlineAction) => void;
};

export type OutlinePanel = Readonly<{ component: Component<OutlineProps> }>;

/** Private presentation slot for a single workspace. The session owns its lifetime. */
export class ProjectOutlineSlot {
	#panel = $state.raw<OutlinePanel>();

	get panel(): OutlinePanel | undefined {
		return this.#panel;
	}

	register(component: Component<OutlineProps>): () => void {
		if (this.#panel) {
			throw new Error('Project Outline is already registered');
		}
		const panel = Object.freeze({ component });
		this.#panel = panel;
		return () => {
			if (this.#panel === panel) {
				this.#panel = undefined;
			}
		};
	}
}

export function createProjectOutlineFrontendEntry(slot: ProjectOutlineSlot): SvelteFrontendEntry {
	return {
		activate(context) {
			context.own(slot.register(ProjectOutline));
		},
	};
}
