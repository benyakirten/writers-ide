import type { Component } from 'svelte';

export type ProjectPresentation<Props extends Record<string, unknown>> = Readonly<{
	component: Component<Props>;
}>;

/** Private presentation slot for a single workspace. The session owns its lifetime. */
export class ProjectPresentationSlot<Props extends Record<string, unknown>> {
	#panel = $state.raw<ProjectPresentation<Props>>();

	get panel(): ProjectPresentation<Props> | undefined {
		return this.#panel;
	}

	register(component: Component<Props>): () => void {
		if (this.#panel) {
			throw new Error('Project presentation is already registered');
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
