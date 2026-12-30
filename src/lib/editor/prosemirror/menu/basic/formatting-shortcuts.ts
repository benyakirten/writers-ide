import type { Dispose, WordProcessingApi } from '@writers-ide/word-processing';
import { type Command, Plugin, PluginKey } from 'prosemirror-state';
import Shortcuts from '$lib/services/shortcuts.svelte';
import { dent, setTextAlignment, toggleTextMark } from './formatting-actions';

const bindings: Record<string, Command> = {
	subscript: (state, dispatch, view) =>
		toggleTextMark('superscript', state, dispatch, view, 'subscript'),
	superscript: (state, dispatch, view) =>
		toggleTextMark('subscript', state, dispatch, view, 'superscript'),
	strikethrough: (state, dispatch, view) => toggleTextMark('strikethrough', state, dispatch, view),
	'align-left': (state, dispatch) => setTextAlignment('left', state, dispatch),
	'align-right': (state, dispatch) => setTextAlignment('right', state, dispatch),
	'align-center': (state, dispatch) => setTextAlignment('center', state, dispatch),
	'align-justify': (state, dispatch) => setTextAlignment('justify', state, dispatch),
	bold: (state, dispatch, view) => toggleTextMark('bold', state, dispatch, view),
	italic: (state, dispatch, view) => toggleTextMark('italic', state, dispatch, view),
	dedent: (state, dispatch) => dent('dedent', state, dispatch),
	indent: (state, dispatch) => dent('indent', state, dispatch),
	underline: (state, dispatch, view) => toggleTextMark('underline', state, dispatch, view),
	overline: (state, dispatch, view) => toggleTextMark('overline', state, dispatch, view),
};

/** Called once per Basic Menu activation, independently of presentation mounts. */
export function registerFormattingShortcuts(api: WordProcessingApi): Dispose {
	return api.registerBehavior({
		id: 'writers-ide.formatting.shortcuts',
		name: 'Basic Menu formatting shortcuts',
		create({ viewId, signal }) {
			return new Plugin({
				key: new PluginKey('basic-menu-formatting-shortcuts'),
				props: {
					handleKeyDown(_view, event) {
						const commands = Shortcuts.get(event) ?? [];
						const configuredActions = commands.map((command) => bindings[command]);
						const actions = configuredActions.filter(Boolean);
						if (actions.length === 0) {
							return false;
						}
						const snapshot = api.snapshot();
						const target = snapshot.views.find((candidate) => candidate.viewId === viewId);
						if (!target || !target.editable) {
							return false;
						}
						// Managed hooks cannot edit through the API. Retain only copied target
						// data until the hook returns, never the live view/state/transaction.
						queueMicrotask(() => {
							let current = target;
							for (const action of actions) {
								if (signal.aborted) {
									return;
								}
								const result = api.runCommand(current, action, { signal });
								if (!result.ok) {
									return;
								}
								const next = api.snapshot().views.find((candidate) => candidate.viewId === viewId);
								if (!next) {
									return;
								}
								current = next;
							}
						});
						// Consume recognized formatting shortcuts even when an action is unavailable.
						return true;
					},
				},
			});
		},
	});
}
