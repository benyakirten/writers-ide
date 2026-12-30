import { afterEach, describe, expect, it, vi } from 'vitest';
import { EditorState } from 'prosemirror-state';
import { schema } from 'prosemirror-schema-basic';
import { EditorMutationGate, editorMutationGate } from './editor-mutation-gate';
import { TabState } from './tabs/tab-state.svelte';
import { TabStateRegistry } from './tabs/tab-state-registry.svelte';
import { ProseMirrorEditors } from '../prosemirror/prose-mirror-editor.svelte';
import { GuardedEditorView } from '../prosemirror/view/guarded-editor-view';
import { PageObserver } from './pagination/page-observer.svelte';
import { workQueue } from './work-queue.svelte';

const cleanups: (() => void)[] = [];
afterEach(() => {
	for (const cleanup of cleanups.splice(0).reverse()) {
		cleanup();
	}
	vi.restoreAllMocks();
	expect(editorMutationGate.confirmed).toBe(false);
});

function tabs(gate: EditorMutationGate) {
	const state = new TabState(gate);
	cleanups.push(() => state.close());
	return state;
}

function view(gate: EditorMutationGate) {
	const editor = new GuardedEditorView(
		document.createElement('div'),
		{
			state: EditorState.create({ schema }),
		},
		gate,
	);
	cleanups.push(() => editor.destroy());
	return editor;
}

function mockObservation() {
	const register = vi.spyOn(PageObserver, 'register').mockImplementation(() => () => {});
	const deregister = vi.spyOn(PageObserver, 'deregister').mockImplementation(() => {});
	const cancel = vi.spyOn(workQueue, 'cancelView').mockImplementation(() => {});
	return { register, deregister, cancel };
}

describe('discard membership', () => {
	it('pins tab order, active identity and data references synchronously without freezing live proxies', () => {
		const gate = new EditorMutationGate();
		const state = tabs(gate);
		const remove = state.create('editor', 'first', { title: 'first' });
		state.create('preview', 'second');
		state.activate('second');
		state.swap('first', 'second');
		const live = state.windows;
		const data = live[1].data;

		gate.confirm();
		gate.assertHealthy();
		const pinned = state.windows;
		expect(pinned).not.toBe(live);
		expect(Object.isFrozen(pinned)).toBe(true);
		expect(Object.isFrozen(pinned[1])).toBe(true);
		expect(pinned[1].data).toBe(data);
		expect(Object.isFrozen(data)).toBe(false);
		live[1].name = 'changed';
		live.reverse();
		live.pop();
		state.windows = [];
		remove();
		state.remove('second');
		state.deactivate();
		expect(state.activate('first')).toBe(false);
		expect(state.activate(0)).toBe(false);
		expect(state.swap('first', 'second')).toBe(false);
		expect(state.swapByIndex(0, 1)).toBe(false);
		expect(state.moveToPosition('first', 0)).toBe(false);
		expect(() => state.create('late', 'late')).toThrow('discard confirmation');
		expect(state.windows).toBe(pinned);
		expect(state.windows.map(({ id, name }) => ({ id, name }))).toEqual([
			{ id: 'second', name: 'preview' },
			{ id: 'first', name: 'editor' },
		]);
		expect(state.active).toBe('second');
		expect(() => pinned.push({ id: 'late', name: 'late' })).toThrow();
		expect(() => {
			pinned[0].id = 'late';
		}).toThrow();
		gate.confirm();
		expect(state.windows).toBe(pinned);
	});

	it('pins component, plugin and visibility lookups across contribution cleanup', () => {
		const gate = new EditorMutationGate();
		const registry = new TabStateRegistry(gate);
		const component = () => ({});
		const owner = Symbol('owner');
		const [, remove] = registry.register({ component, plugin: { component, props: {} } }, 'editor');
		registry.register({ component }, 'hidden');
		registry.setVisibility('hidden', owner, false);
		registry.setVisibility('unregistered', owner, false);
		const live = registry.items;
		const plugin = live.editor.plugin;
		gate.confirm();
		gate.assertHealthy();
		const pinned = registry.items;
		expect(Object.isFrozen(pinned)).toBe(true);
		expect(Object.isFrozen(pinned.editor)).toBe(true);
		expect(pinned.editor.plugin).toBe(plugin);
		expect(Object.isFrozen(plugin)).toBe(false);
		remove();
		registry.deregister('hidden', true);
		registry.releaseVisibility('hidden', owner);
		registry.releaseVisibility('unregistered', owner);
		registry.setVisibility('hidden', owner, true);
		registry.setVisibility('editor', owner, false);
		registry.items = {};
		delete live.editor;
		expect(registry.items).toBe(pinned);
		expect(registry.get('editor')).toBe(component);
		expect(registry.get('hidden')).toBe(component);
		expect(registry.isVisible('editor')).toBe(true);
		expect(registry.isVisible('hidden')).toBe(false);
		expect(registry.isVisible('unregistered')).toBe(false);
		expect(registry.isVisible('unknown')).toBe(true);
		expect(() => registry.register({ component }, 'late')).toThrow('discard confirmation');
	});

	it('pins cleanup invoked by an earlier confirmation listener before registry notification', () => {
		const gate = new EditorMutationGate();
		const owner = Symbol('owner');
		gate.subscribe(() => {
			registry.deregister('editor');
			registry.releaseVisibility('editor', owner);
		});
		const registry = new TabStateRegistry(gate);
		const component = () => ({});
		registry.register({ component }, 'editor');
		registry.setVisibility('editor', owner, false);
		gate.confirm();
		gate.assertHealthy();
		expect(registry.get('editor')).toBe(component);
		expect(registry.isVisible('editor')).toBe(false);
	});

	it('retains every view of a document and stable frozen lookups without destroying on cleanup', () => {
		const observed = mockObservation();
		const gate = new EditorMutationGate();
		const registry = new ProseMirrorEditors(gate);
		const first = view(gate);
		const second = view(gate);
		const third = view(gate);
		const remove = registry.register('document', 'First', first, 'first', first.dom);
		registry.register('document', 'Second', second, 'second', second.dom);
		registry.register('other', 'Third', third, 'third', third.dom);
		const live = registry.editors;
		gate.confirm();
		gate.assertHealthy();
		const pinned = registry.editors;
		const views = registry.getViews('document');
		expect(Object.isFrozen(pinned)).toBe(true);
		expect(Object.isFrozen(pinned.first)).toBe(true);
		expect(Object.isFrozen(views)).toBe(true);
		expect(views.map(({ view }) => view)).toEqual([first, second]);
		expect(pinned.third.view).toBe(third);
		observed.cancel.mockClear();
		observed.deregister.mockClear();
		remove();
		registry.deregister('second');
		registry.deregister('third');
		registry.editors = {};
		live.first.name = 'changed';
		delete live.second;
		expect(registry.editors).toBe(pinned);
		expect(registry.getViews('document')).toBe(views);
		expect(registry.getView('first')).toBe(pinned.first);
		expect(registry.get('document')).toBe(pinned.first);
		expect(pinned.first.name).toBe('First');
		expect(registry.getViews('missing')).toBe(registry.getViews('missing'));
		expect(Object.isFrozen(registry.getViews('missing'))).toBe(true);
		expect(registry.getView('missing')).toBeNull();
		expect(registry.get('missing')).toBeNull();
		expect([first, second, third].every((view) => !view.isDestroyed)).toBe(true);
		expect(observed.cancel).not.toHaveBeenCalled();
		expect(observed.deregister).not.toHaveBeenCalled();
		expect(() => registry.register('late', 'Late', first, 'late', first.dom)).toThrow(
			'discard confirmation',
		);
		expect(observed.register).toHaveBeenCalledTimes(3);
	});

	it('rejects a guarded view using another gate before touching existing membership', () => {
		const observed = mockObservation();
		const gate = new EditorMutationGate();
		const registry = new ProseMirrorEditors(gate);
		const editor = view(new EditorMutationGate());
		expect(() => registry.register('document', 'Editor', editor, 'view', editor.dom)).toThrow(
			'share',
		);
		expect(registry.editors).toEqual({});
		expect(editor.isDestroyed).toBe(false);
		expect(observed.register).not.toHaveBeenCalled();
		expect(observed.cancel).not.toHaveBeenCalled();
	});

	it('keeps unconfirmed registry replacement, visibility and editor disposal behavior', () => {
		mockObservation();
		const gate = new EditorMutationGate();
		const registry = new TabStateRegistry(gate);
		const component = () => ({});
		registry.items = { editor: { component } };
		const owner = Symbol('owner');
		registry.setVisibility('editor', owner, false);
		expect(registry.isVisible('editor')).toBe(false);
		registry.releaseVisibility('editor', Symbol('other'));
		expect(registry.isVisible('editor')).toBe(false);
		registry.releaseVisibility('editor', owner);
		expect(registry.isVisible('editor')).toBe(true);
		registry.deregister('editor');
		expect(registry.get('editor')).not.toBe(component);
		const editors = new ProseMirrorEditors(gate);
		const editor = view(gate);
		const remove = editors.register('document', 'Editor', editor, 'view', editor.dom);
		remove();
		expect(editor.isDestroyed).toBe(true);
		expect(editors.getView('view')).toBeNull();
		remove();
	});

	it('handles already-confirmed construction and releases the existing tab lifetime subscription', () => {
		const gate = new EditorMutationGate();
		const subscribe = gate.subscribe.bind(gate);
		const release = vi.fn();
		vi.spyOn(gate, 'subscribe').mockImplementation((listener) => {
			const unsubscribe = subscribe(listener);
			return () => {
				release();
				unsubscribe();
			};
		});
		const state = tabs(gate);
		state.create('editor', 'first');
		state.close();
		expect(release).toHaveBeenCalledTimes(1);
		gate.confirm();
		const lateTabs = tabs(gate);
		const lateRegistry = new TabStateRegistry(gate);
		const lateEditors = new ProseMirrorEditors(gate);
		gate.assertHealthy();
		expect(Object.isFrozen(lateTabs.windows)).toBe(true);
		expect(lateTabs.active).toBeUndefined();
		expect(Object.isFrozen(lateRegistry.items)).toBe(true);
		expect(Object.isFrozen(lateEditors.editors)).toBe(true);
		expect(() => lateTabs.create('late')).toThrow('discard confirmation');
	});
});
