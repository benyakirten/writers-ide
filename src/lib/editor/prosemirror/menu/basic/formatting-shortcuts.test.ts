import { afterEach, describe, expect, it } from 'vitest';
import { EditorState, TextSelection } from 'prosemirror-state';
import { EditorView } from 'prosemirror-view';
import { history, redo, undo } from 'prosemirror-history';
import { baseKeymap } from 'prosemirror-commands';
import { keymap } from 'prosemirror-keymap';
import {
	createWordProcessingService,
	wordProcessingApi,
	WORD_PROCESSING_PLUGIN_ID,
} from '@writers-ide/word-processing';
import type { SveltePresentation } from '@writers-ide/plugins/svelte';
import Shortcuts from '$lib/services/shortcuts.svelte';
import { PluginHost } from '$lib/plugins/legacy/plugin-host';
import { createApplicationComponentHost } from '$lib/plugins/host/application-component-host.svelte';
import { BarItemRegistry } from '$lib/editor/state/docking/bar-item-registry.svelte';
import { TabStateRegistry } from '$lib/editor/state/tabs/tab-state-registry.svelte';
import {
	createWordProcessingFrontendEntry,
	createWordProcessingPlugin,
} from '../../word-processing.svelte';
import { createShortcuts } from '../../plugins/shortcut.plugin';
import { schema } from '../../view/schema';
import { createFormattingFrontendEntry, createFormattingPlugin } from './menu';
import { registerFormattingShortcuts } from './formatting-shortcuts';

const cleanups: (() => void)[] = [];
const originalShortcuts = { ...Shortcuts.commandsToShortcuts };
afterEach(async () => {
	for (const cleanup of cleanups.splice(0).reverse()) {
		cleanup();
	}
	await Promise.resolve();
	Shortcuts.commandsToShortcuts = { ...originalShortcuts };
	document.body.replaceChildren();
});

function fixture() {
	Shortcuts.commandsToShortcuts = {};
	Shortcuts.add({ bold: 'meta-b', undo: 'meta-z', redo: 'meta-y' });
	const mount = document.createElement('div');
	document.body.append(mount);
	const doc = schema.node(
		'doc',
		null,
		schema.node('page', null, schema.node('paragraph', null, schema.text('Writer'))),
	);
	const baseline = [history(), createShortcuts({ undo, redo }), keymap(baseKeymap)];
	const view = new EditorView(mount, {
		state: EditorState.create({
			doc,
			selection: TextSelection.create(doc, 2, 8),
			plugins: baseline,
		}),
	});
	cleanups.push(() => view.destroy());
	const sources = {
		listViews: () => [{ viewId: 'view', documentId: 'doc', name: 'Test', view }],
		activeViewId: () => 'view',
		subscribe: () => () => {},
	};
	function press(key: string, modifiers: KeyboardEventInit = { metaKey: true }) {
		const event = new KeyboardEvent('keydown', { key, ...modifiers });
		return view.someProp('handleKeyDown', (handler) => handler(view, event)) ?? false;
	}
	function marked(name = 'bold') {
		return view.state.doc.rangeHasMark(2, 8, schema.marks[name]);
	}
	return { view, baseline, sources, press, marked };
}

describe('Basic Menu formatting shortcuts', () => {
	it('uses live shortcut preferences, coexists with baseline keys, and dispatches only after the managed hook', async () => {
		const f = fixture();
		const api = createWordProcessingService(f.sources);
		cleanups.push(() => api.dispose());
		const remove = registerFormattingShortcuts(api);
		expect(api.behaviors()).toMatchObject([{ status: 'active' }]);
		expect(f.view.state.plugins).toHaveLength(f.baseline.length + 1);
		expect(f.press('b')).toBe(true);
		expect(f.marked()).toBe(false);
		await Promise.resolve();
		expect(f.marked()).toBe(true);
		Shortcuts.register('bold', 'ctrl-q');
		expect(f.press('b')).toBe(false);
		expect(f.press('q', { ctrlKey: true })).toBe(true);
		await Promise.resolve();
		expect(f.marked()).toBe(false);
		remove();
		expect(api.behaviors()).toEqual([]);
		expect(f.view.state.plugins).toEqual(f.baseline);
		expect(f.press('q', { ctrlKey: true })).toBe(false);
	});

	it('drops queued edits when selection changes or the behavior is removed, and toggles caret Bold', async () => {
		const f = fixture();
		const api = createWordProcessingService(f.sources);
		cleanups.push(() => api.dispose());
		const remove = registerFormattingShortcuts(api);
		f.press('b');
		f.view.dispatch(f.view.state.tr.setSelection(TextSelection.create(f.view.state.doc, 3, 7)));
		await Promise.resolve();
		expect(f.marked()).toBe(false);
		f.press('b');
		remove();
		await Promise.resolve();
		expect(f.marked()).toBe(false);
		registerFormattingShortcuts(api);
		f.view.dispatch(f.view.state.tr.setSelection(TextSelection.create(f.view.state.doc, 3)));
		expect(f.press('b')).toBe(true);
		await Promise.resolve();
		expect(f.marked()).toBe(false);
		expect(f.view.state.storedMarks?.map(({ type }) => type.name)).toEqual(['bold']);
		expect(f.press('b')).toBe(true);
		await Promise.resolve();
		expect(f.view.state.storedMarks).toEqual([]);
	});

	for (const [command, mark] of [
		['bold', 'bold'],
		['italic', 'italic'],
		['underline', 'underline'],
		['overline', 'overline'],
		['strikethrough', 'strikethrough'],
		// Retain the existing keyboard command mapping, including its script direction.
		['subscript', 'superscript'],
		['superscript', 'subscript'],
	] as const) {
		it(`retains the existing ${command} keyboard action`, async () => {
			const f = fixture();
			Shortcuts.commandsToShortcuts = {};
			Shortcuts.register(command, 'meta-q');
			const api = createWordProcessingService(f.sources);
			cleanups.push(() => api.dispose());
			registerFormattingShortcuts(api);
			expect(f.press('q')).toBe(true);
			await Promise.resolve();
			expect(f.marked(mark)).toBe(true);
			f.press('q');
			await Promise.resolve();
			expect(f.marked(mark)).toBe(false);
		});
	}

	for (const command of [
		'indent',
		'dedent',
		'align-left',
		'align-right',
		'align-center',
		'align-justify',
	]) {
		it(`retains the existing ${command} paragraph action`, async () => {
			const f = fixture();
			f.view.dispatch(f.view.state.tr.setNodeMarkup(1, null, { indent: 2 }));
			Shortcuts.commandsToShortcuts = {};
			Shortcuts.register(command, 'meta-q');
			const api = createWordProcessingService(f.sources);
			cleanups.push(() => api.dispose());
			registerFormattingShortcuts(api);
			f.press('q');
			await Promise.resolve();
			const attrs = f.view.state.doc.nodeAt(1)!.attrs;
			if (command === 'indent' || command === 'dedent') {
				expect(attrs.indent).toBe(command === 'indent' ? 3 : 1);
			} else {
				expect(attrs.align).toBe(command.slice(6));
				expect(attrs.indent).toBe(0);
			}
		});
	}

	for (const wrapper of ['frontend', 'legacy'] as const) {
		it(`${wrapper}: activation owns exactly one handler through menu/provider restarts and retains history`, async () => {
			const f = fixture();
			let start: () => void;
			let stopMenu: () => void;
			let stopProvider: () => void;
			if (wrapper === 'legacy') {
				const register = () => () => {};
				const host = new PluginHost<SveltePresentation>({
					registries: { toolbar: { register }, view: { register }, command: { register } },
				});
				host.register(createWordProcessingPlugin(f.sources));
				host.register(createFormattingPlugin());
				start = () => {
					expect(host.activate('writers-ide.formatting').status).toBe('active');
				};
				stopMenu = () => {
					host.deactivate('writers-ide.formatting');
				};
				stopProvider = () => {
					host.deactivate(WORD_PROCESSING_PLUGIN_ID, { cascade: true });
				};
				cleanups.push(stopProvider);
			} else {
				const assembly = createApplicationComponentHost({
					bars: new BarItemRegistry(),
					views: new TabStateRegistry(),
				});
				assembly.host.register({
					slotId: 'provider',
					identity: {
						packageId: '@writers-ide/word-processing',
						componentId: 'editor',
						projectOpeningId: null,
					},
					provides: [wordProcessingApi],
					commands: [],
					dependencies: [],
					capabilities: [],
					activate: createWordProcessingFrontendEntry(f.sources).activate,
				});
				assembly.host.register({
					slotId: 'menu',
					identity: {
						packageId: '@writers-ide/basic-menu',
						componentId: 'toolbar',
						projectOpeningId: null,
					},
					commands: [],
					capabilities: ['contributions.toolbar'],
					dependencies: [
						{ alias: 'editor', providerSlot: 'provider', apis: [wordProcessingApi], commands: [] },
					],
					activate: createFormattingFrontendEntry().activate,
				});
				start = () => {
					expect(assembly.host.activate('menu').status).toBe('active');
				};
				stopMenu = () => {
					assembly.host.deactivate('menu');
				};
				stopProvider = () => {
					assembly.host.deactivate('provider', { cascade: true });
				};
				cleanups.push(() => assembly.dispose());
			}
			start();
			for (const stop of [stopMenu, stopProvider, stopMenu, stopProvider]) {
				expect(f.view.state.plugins).toHaveLength(f.baseline.length + 1);
				f.press('b');
				await Promise.resolve();
				expect(f.marked()).toBe(true);
				stop();
				await Promise.resolve();
				expect(f.view.isDestroyed).toBe(false);
				expect(f.view.state.plugins).toEqual(f.baseline);
				expect(f.press('b')).toBe(false);
				expect(f.marked()).toBe(true);
				expect(f.press('z')).toBe(true);
				expect(f.marked()).toBe(false);
				expect(f.press('y')).toBe(true);
				expect(f.marked()).toBe(true);
				f.press('z');
				start();
			}
		});
	}
});
