import type { EditorState } from 'prosemirror-state';
import Editors, { ProseMirrorEditors } from '../prosemirror/prose-mirror-editor.svelte';
import { GuardedEditorView } from '../prosemirror/view/guarded-editor-view';
import ProseMirrorView from '../prosemirror/view/ProseMirrorView.svelte';
import TabState, { TabState as WorkspaceTabs } from './tabs/tab-state.svelte';
import TabRegistry, { TabStateRegistry } from './tabs/tab-state-registry.svelte';
import { EditorMutationGate, editorMutationGate } from './editor-mutation-gate';

export type WorkspaceDiscardCapture = {
	readonly views: readonly {
		readonly viewId: string;
		readonly documentId: string;
		readonly state: EditorState;
	}[];
	readonly buffers: readonly {
		readonly id: string;
		readonly name: string;
	}[];
};

export interface WorkspaceDiscardFence {
	readonly confirmed: boolean;
	confirmDiscard(): Promise<WorkspaceDiscardCapture>;
}

type WorkspaceDiscardOwners = {
	gate: EditorMutationGate;
	editors: ProseMirrorEditors;
	tabs: WorkspaceTabs;
	registry: TabStateRegistry;
};

/** Application-only cutoff. The caller owns consent, native acceptance and cleanup. */
export function createWorkspaceDiscardFence(owners: WorkspaceDiscardOwners): WorkspaceDiscardFence {
	let result: Promise<WorkspaceDiscardCapture> | null = null;

	async function capture(): Promise<WorkspaceDiscardCapture> {
		owners.gate.assertHealthy();
		const windows = owners.tabs.windows;
		const editors = owners.editors.editors;
		const items = owners.registry.items;
		const memberships = [windows, editors, items];
		const pinned = memberships.every(
			(membership) =>
				Object.isFrozen(membership) && Object.values(membership).every(Object.isFrozen),
		);
		if (!pinned) {
			throw new Error('Discard capture requires pinned editor, tab and component owners');
		}
		await owners.gate.whenIdle();
		owners.gate.assertHealthy();
		const buffers = windows.map(({ id, name }) => Object.freeze({ id, name }));
		const registered = Object.values(editors);
		for (const buffer of buffers) {
			const component = owners.registry.get(buffer.name);
			if (
				component === ProseMirrorView &&
				!registered.some((editor) => editor.documentId === buffer.id)
			) {
				throw new Error('Discard capture requires every editor buffer to be mounted');
			}
		}
		const views = registered.map(({ viewId, documentId, view }) => {
			if (
				view.isDestroyed ||
				!(view instanceof GuardedEditorView) ||
				view.mutationGate !== owners.gate ||
				!buffers.some((buffer) => buffer.id === documentId)
			) {
				throw new Error('Discard capture found an unavailable or unowned editor view');
			}
			return Object.freeze({ viewId, documentId, state: view.state });
		});
		owners.gate.assertHealthy();
		return Object.freeze({ views: Object.freeze(views), buffers: Object.freeze(buffers) });
	}

	function confirmDiscard(): Promise<WorkspaceDiscardCapture> {
		if (result) {
			return result;
		}
		let resolve!: (capture: WorkspaceDiscardCapture) => void;
		let reject!: (error: unknown) => void;
		result = new Promise<WorkspaceDiscardCapture>((accept, refuse) => {
			resolve = accept;
			reject = refuse;
		});
		// Retain the result before subscribers or cleanup can reenter confirmation.
		owners.gate.confirm();
		void capture().then(resolve, (error: unknown) => {
			owners.gate.fail(error);
			reject(error);
		});
		return result;
	}

	return Object.freeze({
		get confirmed() {
			return owners.gate.confirmed;
		},
		confirmDiscard,
	});
}

export const workspaceDiscardFence = createWorkspaceDiscardFence({
	gate: editorMutationGate,
	editors: Editors,
	tabs: TabState,
	registry: TabRegistry,
});
