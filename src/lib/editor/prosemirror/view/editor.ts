import { Node as ProseMirrorNode } from 'prosemirror-model';
import { baseKeymap } from 'prosemirror-commands';
import { keymap } from 'prosemirror-keymap';
import { EditorView } from 'prosemirror-view';

import { Registry } from '$lib/utils/registry';
import proseMirrorEventBus, {
	ProseMirrorEventBusEventType,
} from '$lib/editor/state/event-bus.svelte';
import ProseMirrorPlugins from '../plugins.svelte';
import { undo, redo, history } from 'prosemirror-history';
import { EditorState, type Plugin, Transaction } from 'prosemirror-state';
import { createShortcuts } from '../plugins/shortcut.plugin';
import { ActionUtilities } from './actions';

import Editors from '../prose-mirror-editor.svelte';
import { normalizePageIndexes } from './page-indexes';
import { backspaceKeymap, backspaceWithoutOutdentKeymap } from './backspace';
import { GuardedEditorView } from './guarded-editor-view';
import { editorMutationGate } from '../../state/editor-mutation-gate';
import type { PageLayoutManager } from '../../state/pagination/page-layout.svelte';

type ProjectPageView = {
	layout: PageLayoutManager;
	verification: Plugin;
	pageWindow?: Plugin;
	gitHistory?: boolean;
	inlineCatchUp?: boolean;
};

function createProseMirrorState(
	id: string,
	initialState: ProseMirrorNode,
	projectChapter?: ProjectPageView,
) {
	const plugins = ProseMirrorPlugins.pluginRegistryFunctions.map((fn) => fn(id));
	const useProseMirrorHistory = !projectChapter?.gitHistory;
	return EditorState.create({
		doc: initialState,
		plugins: [
			...(projectChapter ? [projectChapter.verification] : []),
			...(projectChapter?.pageWindow ? [projectChapter.pageWindow] : []),
			...(useProseMirrorHistory ? [history()] : []),
			createShortcuts({
				splitParagraph: (state, dispatch) => ActionUtilities.splitParagraph(state, dispatch),
				...(useProseMirrorHistory ? { undo, redo } : {}),
			}),
			keymap(projectChapter ? backspaceWithoutOutdentKeymap : backspaceKeymap),
			keymap(baseKeymap),
			...plugins,
		],
	});
}

export function createView(
	id: string,
	fileName: string,
	initialState: ProseMirrorNode,
	el: HTMLElement,
	viewport: HTMLElement = el,
	projectChapter?: ProjectPageView,
): () => void {
	if (editorMutationGate.confirmed) {
		throw new Error('Editor view creation rejected after discard confirmation');
	}
	let state = createProseMirrorState(id, initialState, projectChapter);
	const indexed = normalizePageIndexes(state.tr);
	if (indexed.docChanged) {
		state = state.apply(indexed);
	}
	const view = new GuardedEditorView(el, { state }, editorMutationGate, (view, transaction) =>
		handleTransaction(id, view, transaction),
	);

	try {
		const obsId = crypto.randomUUID();
		const deregister = Editors.register(
			id,
			fileName,
			view,
			obsId,
			viewport,
			projectChapter?.layout,
			projectChapter?.inlineCatchUp,
		);
		return () => deregister();
	} catch (error) {
		view.destroy();
		throw error;
	}
}

export const TransactionHandlerRegistry = new Registry<
	(view: EditorView, tr: Transaction) => Transaction
>();

function handleTransaction(id: string, view: GuardedEditorView, transaction: Transaction) {
	for (const handler of TransactionHandlerRegistry.values()) {
		transaction = handler(view, transaction);
	}

	if (transaction.docChanged) {
		normalizePageIndexes(transaction);
	}
	const applied = view.state.applyTransaction(transaction);
	if (applied.transactions.length === 0) {
		return;
	}
	// Appended transactions have their own before/doc coordinates. Notify for each
	// accepted transaction while the old DOM is still available to invalidation.
	for (const accepted of applied.transactions) {
		proseMirrorEventBus.update({
			id,
			event: { type: ProseMirrorEventBusEventType.PreUpdate, view, tr: accepted },
		});
	}
	return applied.state;
}
