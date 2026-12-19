import type { EditorView } from 'prosemirror-view';
import { EditorMutationGate, editorMutationGate } from '../state/editor-mutation-gate';
import { GuardedEditorView } from './view/guarded-editor-view';
import { PageObserver } from '../state/page-observer.svelte';
import { workQueue } from '../state/work-queue.svelte';

export type EditorDetails = {
	name: string;
	documentId: string;
	viewId: string;
	view: EditorView;
};

export class ProseMirrorEditors {
	/** View identity is independent of document identity; shared editing is not implemented yet. */
	#editors = $state<Record<string, EditorDetails>>({});
	#pinnedEditors = $state.raw<Record<string, EditorDetails> | null>(null);
	#pinnedDocuments = new Map<string, EditorDetails[]>();
	#emptyViews: EditorDetails[] = [];

	constructor(private readonly gate: EditorMutationGate = editorMutationGate) {
		Object.freeze(this.#emptyViews);
		gate.subscribe(() => this.pinMembership());
	}

	get editors(): Record<string, EditorDetails> {
		if (this.gate.confirmed) {
			this.pinMembership();
		}
		return this.#pinnedEditors ?? this.#editors;
	}

	set editors(editors: Record<string, EditorDetails>) {
		if (!this.gate.confirmed) {
			this.#editors = editors;
		}
	}

	private pinMembership(): void {
		if (this.#pinnedEditors) {
			return;
		}
		const entries = Object.entries(this.#editors).map(([id, editor]) => [
			id,
			Object.freeze({ ...editor }),
		]);
		const editors: Record<string, EditorDetails> = Object.fromEntries(entries);
		for (const editor of Object.values(editors)) {
			let views = this.#pinnedDocuments.get(editor.documentId);
			if (!views) {
				views = [];
				this.#pinnedDocuments.set(editor.documentId, views);
			}
			views.push(editor);
		}
		for (const views of this.#pinnedDocuments.values()) {
			Object.freeze(views);
		}
		this.#pinnedEditors = Object.freeze(editors);
	}

	private assertRegistrationAllowed(view: EditorView): void {
		if (this.gate.confirmed) {
			throw new Error('Editor registration rejected after discard confirmation');
		}
		if (view instanceof GuardedEditorView && view.mutationGate !== this.gate) {
			throw new Error('Registered editor must share the registry mutation gate');
		}
	}

	register(
		documentId: string,
		name: string,
		view: EditorView,
		viewId: string,
		viewport: HTMLElement,
	): () => void {
		this.assertRegistrationAllowed(view);
		this.deregister(viewId);
		this.assertRegistrationAllowed(view);
		this.editors[viewId] = { name, documentId, viewId, view };

		PageObserver.register(viewId, documentId, view, viewport);

		const registration = this.editors[viewId];
		return () => {
			if (this.editors[viewId] === registration) {
				this.deregister(viewId);
			}
		};
	}

	deregister(viewId: string): void {
		if (this.gate.confirmed) {
			return;
		}
		workQueue.cancelView(viewId);
		PageObserver.deregister(viewId);
		this.editors[viewId]?.view.destroy();
		delete this.editors[viewId];
	}

	getView(viewId: string): EditorDetails | null {
		return this.editors[viewId] ?? null;
	}

	getViews(documentId: string): EditorDetails[] {
		if (this.gate.confirmed) {
			this.pinMembership();
		}
		if (this.#pinnedEditors) {
			return this.#pinnedDocuments.get(documentId) ?? this.#emptyViews;
		}
		return Object.values(this.editors).filter((editor) => editor.documentId === documentId);
	}

	/** Compatibility lookup for document-oriented menu callers. */
	get(documentId: string): EditorDetails | null {
		return this.getViews(documentId)[0] ?? null;
	}
}

const Editors = new ProseMirrorEditors();
export default Editors;
