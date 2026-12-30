import { IdGenerator } from '$lib/services/ids';
import { EditorMutationGate, editorMutationGate } from '../editor-mutation-gate';
import proseMirrorEventBus, { ProseMirrorEventBusEventType } from '../event-bus.svelte';

export type TabData = {
	id: string;
	data?: object;
	name: string;
};

export class TabState {
	#windows = $state<TabData[]>([]);
	#pinnedWindows = $state.raw<TabData[] | null>(null);
	#pinnedActive: string | undefined;
	private unsub: () => void;
	private unsubscribeGate: () => void;

	get windows(): TabData[] {
		if (this.gate.confirmed) {
			this.pinMembership();
		}
		return this.#pinnedWindows ?? this.#windows;
	}

	set windows(windows: TabData[]) {
		if (!this.gate.confirmed) {
			this.#windows = windows;
		}
	}

	#active = $state<string | null>(null);
	get active(): string | undefined {
		if (this.gate.confirmed) {
			this.pinMembership();
		}
		if (this.#pinnedWindows) {
			return this.#pinnedActive;
		}
		return this.#windows.find((window) => window.id === this.#active)?.id;
	}

	constructor(private readonly gate: EditorMutationGate = editorMutationGate) {
		this.unsubscribeGate = gate.subscribe(() => this.pinMembership());
		this.unsub = proseMirrorEventBus.subscribe(({ id, event }) => {
			if (event.type === ProseMirrorEventBusEventType.SetActiveTab) {
				this.activate(id);
			}
		});
	}

	private pinMembership(): void {
		if (this.#pinnedWindows) {
			return;
		}
		this.#pinnedActive = this.#windows.find((window) => window.id === this.#active)?.id;
		const windows = this.#windows.map((window) => Object.freeze({ ...window }));
		Object.freeze(windows);
		this.#pinnedWindows = windows;
	}

	close() {
		this.unsub();
		this.unsubscribeGate();
	}

	activate(id: string | number): boolean {
		if (this.gate.confirmed) {
			return false;
		}
		if (typeof id === 'number') {
			if (id >= this.windows.length) {
				return false;
			}

			this.#active = this.windows[id].id;
			return true;
		}

		const active = this.windows.find((item) => item.id === id);
		if (!active) {
			return false;
		}

		this.#active = active.id;
		return true;
	}

	deactivate(): void {
		if (this.gate.confirmed) {
			return;
		}
		this.#active = null;
	}

	create(name: string, id: string = IdGenerator.generate(), data?: object): () => void {
		if (this.gate.confirmed) {
			throw new Error('Tab creation rejected after discard confirmation');
		}
		if (this.windows.find((item) => item.id === id)) {
			throw new Error(`Tab with id ${id} already exists`);
		}

		this.windows.push({ id, name, data });

		if (this.windows.length === 1) {
			this.#active = id;
		}

		return () => this.remove(id);
	}

	remove(id: string): void {
		if (this.gate.confirmed) {
			return;
		}
		const index = this.windows.findIndex((item) => item.id === id);
		if (index === -1) {
			return;
		}

		this.windows.splice(index, 1);
		if (this.#active === id) {
			this.#active = this.windows[0]?.id ?? null;
		}
	}

	swap(id1: string, id2: string): boolean {
		if (this.gate.confirmed) {
			return false;
		}
		const index1 = this.windows.findIndex((item) => item.id === id1);
		const index2 = this.windows.findIndex((item) => item.id === id2);

		if (index1 === -1 || index2 === -1) {
			return false;
		}

		const temp = this.windows[index1];
		this.windows[index1] = this.windows[index2];
		this.windows[index2] = temp;

		return true;
	}

	private isValidWindowIndex(index: number): boolean {
		return index >= 0 && index < this.windows.length;
	}

	swapByIndex(index1: number, index2: number): boolean {
		if (this.gate.confirmed) {
			return false;
		}
		if (!this.isValidWindowIndex(index1) || !this.isValidWindowIndex(index2)) {
			return false;
		}

		const temp = this.windows[index1];
		this.windows[index1] = this.windows[index2];
		this.windows[index2] = temp;

		return true;
	}

	moveToPosition(id: string | number, position: number): boolean {
		if (this.gate.confirmed) {
			return false;
		}
		const index = typeof id === 'number' ? id : this.windows.findIndex((item) => item.id === id);

		if (index === -1 || position < 0 || position >= this.windows.length) {
			return false;
		}

		const [item] = this.windows.splice(index, 1);
		this.windows.splice(position, 0, item);

		return true;
	}
}

const tabState = new TabState();
export default tabState;
