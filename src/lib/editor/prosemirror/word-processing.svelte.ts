import type {
	SvelteFrontendContext,
	SvelteFrontendEntry,
	SveltePlugin,
	SveltePluginContext,
} from '@writers-ide/plugins/svelte';
import {
	createWordProcessingConnection,
	createWordProcessingService,
	WORD_PROCESSING_PLUGIN_ID,
	wordProcessingApi,
	type WordProcessingSources,
} from '@writers-ide/word-processing';
import { createFencedWordProcessingService } from '../../../../packages-js/word-processing/src/service.svelte';
import { editorMutationGate } from '../state/editor-mutation-gate';
import Editors from './prose-mirror-editor.svelte';
import { PageObserver } from '../state/pagination/page-observer.svelte';
import { normalizePageIndexes } from './view/page-indexes';
import TabState from '../state/tabs/tab-state.svelte';
import eventBus, { ProseMirrorEventBusEventType } from '../state/event-bus.svelte';

/** Application composition only; plugin consumers use the public provider contract. */
export const defaultWordProcessingSources: WordProcessingSources = {
	listViews: () => Object.values(Editors.editors),
	invalidateLayout: (viewId: string) => PageObserver.invalidate(viewId),
	activeViewId: () => {
		const projectChapter = Object.values(Editors.editors).find(
			(entry) => entry.projectChapterLayout,
		);
		if (projectChapter) {
			return projectChapter.viewId;
		}
		const documentId = TabState.active;
		return documentId ? Editors.get(documentId)?.viewId : null;
	},
	subscribe: (listener) =>
		eventBus.subscribe(({ event }) => {
			if (
				event.type === ProseMirrorEventBusEventType.Init ||
				event.type === ProseMirrorEventBusEventType.Update ||
				event.type === ProseMirrorEventBusEventType.SetActiveTab ||
				event.type === ProseMirrorEventBusEventType.ActiveProjectViewChanged
			) {
				listener();
			}
		}),
};

function activateWordProcessing(
	context: SvelteFrontendContext | SveltePluginContext,
	sources: WordProcessingSources,
	ownCleanup?: (cleanup: Promise<void>) => void,
): void {
	const editorSources: WordProcessingSources = {
		...sources,
		prepareTransaction: (transaction) =>
			normalizePageIndexes(sources.prepareTransaction?.(transaction) ?? transaction),
	};
	const fenced =
		sources === defaultWordProcessingSources
			? createFencedWordProcessingService(editorSources, editorMutationGate)
			: null;
	const service = fenced?.service ?? createWordProcessingService(editorSources);
	function dispose(): void {
		if (!fenced || !ownCleanup) {
			service.dispose();
			return;
		}
		let disposalFailed = false;
		let disposalFailure: unknown;
		try {
			service.dispose();
		} catch (error) {
			disposalFailed = true;
			disposalFailure = error;
		}
		async function finishCleanup(): Promise<void> {
			try {
				await fenced!.whenCleanupSettled();
			} catch (error) {
				if (disposalFailed) {
					throw new AggregateError([disposalFailure, error], 'Word-processing cleanup failed');
				}
				throw error;
			}
			if (disposalFailed) {
				throw disposalFailure;
			}
		}
		ownCleanup(finishCleanup());
	}
	context.own(dispose);
	context.apis.provide(wordProcessingApi, (connection) =>
		createWordProcessingConnection(service, connection),
	);
}

export function createWordProcessingFrontendEntry(
	sources: WordProcessingSources = defaultWordProcessingSources,
	ownCleanup?: (cleanup: Promise<void>) => void,
): SvelteFrontendEntry {
	return { activate: (context) => activateWordProcessing(context, sources, ownCleanup) };
}

/** Owns API resources, not the existing editor views, schema, history or pagination. */
export function createWordProcessingPlugin(
	sources: WordProcessingSources = defaultWordProcessingSources,
): SveltePlugin {
	return {
		manifest: {
			id: WORD_PROCESSING_PLUGIN_ID,
			version: '0.1.0',
			apiVersion: 1,
			name: 'Editor integration',
			description:
				'Lets plugins work with the document editor. Disabling this stops dependent plugins, but leaves your document open and editable.',
			capabilities: [],
			provides: [wordProcessingApi],
		},
		activate: (context) => activateWordProcessing(context, sources),
	};
}
