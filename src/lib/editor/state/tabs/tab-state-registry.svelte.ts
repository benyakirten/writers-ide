import type { SveltePresentation } from '@writers-ide/plugins/svelte';
import type { Component } from 'svelte';
import ErrorTab from '../../prosemirror/ErrorTab.svelte';
import type { ModularComponentProps } from '../shared.types';
import { EditorMutationGate, editorMutationGate } from '../editor-mutation-gate';

export type TabComponentProps = ModularComponentProps & {
	id: string;
	data?: object;
};
export type TabComponent = Component<TabComponentProps>;
export type TabItem = {
	component?: TabComponent;
	plugin?: SveltePresentation;
};

export class TabStateRegistry {
	#items = $state<Record<string, TabItem>>({});
	#pinnedItems = $state.raw<Record<string, TabItem> | null>(null);
	#visibility = $state<Record<string, { owner: symbol; visible: boolean }>>({});
	#pinnedVisibility: Record<string, boolean> = {};

	constructor(private readonly gate: EditorMutationGate = editorMutationGate) {
		gate.subscribe(() => this.pinMembership());
	}

	get items(): Record<string, TabItem> {
		if (this.gate.confirmed) {
			this.pinMembership();
		}
		return this.#pinnedItems ?? this.#items;
	}

	set items(items: Record<string, TabItem>) {
		if (!this.gate.confirmed) {
			this.#items = items;
		}
	}

	private pinMembership(): void {
		if (this.#pinnedItems) {
			return;
		}
		const items = Object.entries(this.#items).map(([id, item]) => [id, Object.freeze({ ...item })]);
		const visibility = Object.entries(this.#visibility).map(([id, entry]) => [id, entry.visible]);
		this.#pinnedVisibility = Object.freeze(Object.fromEntries(visibility));
		this.#pinnedItems = Object.freeze(Object.fromEntries(items));
	}

	setVisibility(id: string, owner: symbol, visible: boolean): void {
		if (this.gate.confirmed) {
			return;
		}
		if (this.#visibility[id]?.owner !== owner || this.#visibility[id]?.visible !== visible) {
			this.#visibility[id] = { owner, visible };
		}
	}

	releaseVisibility(id: string, owner: symbol): void {
		if (this.gate.confirmed) {
			this.pinMembership();
		}
		if (this.#visibility[id]?.owner === owner) {
			delete this.#visibility[id];
		}
	}

	isVisible(id: string): boolean {
		if (this.gate.confirmed) {
			this.pinMembership();
		}
		if (this.#pinnedItems) {
			return this.#pinnedVisibility[id] ?? true;
		}
		return this.#visibility[id]?.visible ?? true;
	}

	register(item: TabItem, id: string): [string, () => void] {
		if (this.gate.confirmed) {
			throw new Error('Tab registration rejected after discard confirmation');
		}
		delete this.#visibility[id];
		this.items[id] = item;
		return [id, () => this.deregister(id)];
	}

	deregister(id: string, preserveVisibility = false) {
		if (this.gate.confirmed) {
			this.pinMembership();
		}
		delete this.#items[id];
		if (!preserveVisibility) {
			delete this.#visibility[id];
		}
	}

	get(name: string): TabComponent {
		return this.items[name]?.component ?? ErrorTab;
	}
}

const TabRegistry = new TabStateRegistry();
export default TabRegistry;
