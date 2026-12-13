import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { EditorState, Plugin, TextSelection } from 'prosemirror-state';
import { schema } from 'prosemirror-schema-basic';
import { EditorView, type DirectEditorProps } from 'prosemirror-view';
import { ProseMirrorEditors } from '../prosemirror/prose-mirror-editor.svelte';
import { GuardedEditorView } from '../prosemirror/view/guarded-editor-view';
import ProseMirrorView from '../prosemirror/view/ProseMirrorView.svelte';
import { EditorMutationGate, editorMutationGate } from './editor-mutation-gate';
import { PageObserver } from './page-observer.svelte';
import { TabState } from './tab-state.svelte';
import { TabStateRegistry } from './tab-state-registry.svelte';
import { workQueue } from './work-queue.svelte';
import {
	createWorkspaceDiscardFence,
	type WorkspaceDiscardCapture,
} from './workspace-discard-fence.svelte';

const cleanups: (() => void)[] = [];

beforeEach(() => {
	vi.spyOn(PageObserver, 'register').mockImplementation(() => () => {});
	vi.spyOn(PageObserver, 'deregister').mockImplementation(() => {});
	vi.spyOn(workQueue, 'cancelView').mockImplementation(() => {});
});

afterEach(() => {
	for (const cleanup of cleanups.splice(0).reverse()) {
		cleanup();
	}
	vi.restoreAllMocks();
	document.body.replaceChildren();
	expect(editorMutationGate.confirmed).toBe(false);
});

function createTabs(gate: EditorMutationGate) {
	const tabs = new TabState(gate);
	cleanups.push(() => tabs.close());
	return tabs;
}

function createState(plugins: Plugin[] = []) {
	const paragraph = schema.node('paragraph', null, schema.text('hello'));
	return EditorState.create({ doc: schema.node('doc', null, paragraph), plugins });
}

function createView(gate: EditorMutationGate, props: Partial<DirectEditorProps> = {}) {
	const mount = document.createElement('div');
	document.body.append(mount);
	const view = new GuardedEditorView(mount, { state: createState(), ...props }, gate);
	cleanups.push(() => view.destroy());
	return view;
}

function fixture() {
	const gate = new EditorMutationGate();
	const editors = new ProseMirrorEditors(gate);
	const tabs = createTabs(gate);
	const registry = new TabStateRegistry(gate);
	registry.register({ component: ProseMirrorView }, 'editor');
	const owners = { gate, editors, tabs, registry };
	const fence = createWorkspaceDiscardFence(owners);
	function addView(documentId = 'document', viewId = 'view', view = createView(gate)) {
		if (!tabs.windows.some(({ id }) => id === documentId)) {
			tabs.create('editor', documentId);
		}
		const remove = editors.register(documentId, viewId, view, viewId, view.dom);
		return { view, remove };
	}
	return { ...owners, fence, addView };
}

describe('workspace discard fence', () => {
	it('leaves input and membership live until confirmation, then reuses one promise and capture', async () => {
		const { gate, fence, tabs, addView } = fixture();
		expect(fence.confirmed).toBe(false);
		const { view } = addView();
		view.dispatch(view.state.tr.insertText('accepted', 1));
		tabs.create('preview', 'preview');
		const accepted = view.state;
		const notify = vi.fn();
		gate.subscribe(notify);
		const pending = fence.confirmDiscard();
		expect(fence.confirmed).toBe(true);
		expect(gate.admit()).toBeNull();
		expect(view.editable).toBe(false);
		expect(fence.confirmDiscard()).toBe(pending);
		view.dispatch(view.state.tr.insertText('rejected', 1));
		view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, 2)));
		expect(view.state).toBe(accepted);
		expect(() => tabs.create('editor', 'late')).toThrow('discard confirmation');
		const capture = await pending;
		expect(capture.views[0].state).toBe(accepted);
		expect(fence.confirmDiscard()).toBe(pending);
		expect(await fence.confirmDiscard()).toBe(capture);
		expect(notify).toHaveBeenCalledTimes(1);
		gate.assertHealthy();
	});

	it('retains the promise before confirmation subscribers can reenter', async () => {
		const { gate, fence } = fixture();
		let reentered: Promise<WorkspaceDiscardCapture> | undefined;
		gate.subscribe(() => {
			expect(fence.confirmed).toBe(true);
			reentered = fence.confirmDiscard();
		});
		const pending = fence.confirmDiscard();
		expect(reentered).toBe(pending);
		expect(await pending).toEqual({ buffers: [], views: [] });
	});

	it('waits for an entered dispatch root, appends and view update after reentrant confirmation', async () => {
		const { gate, fence, addView } = fixture();
		let pending: Promise<WorkspaceDiscardCapture> | undefined;
		const completed = vi.fn();
		const filter = vi.fn(() => {
			pending = fence.confirmDiscard();
			void pending.then(completed);
			expect(fence.confirmed).toBe(true);
			expect(completed).not.toHaveBeenCalled();
			return true;
		});
		const append = vi.fn((_transactions, _old, state: EditorState) =>
			state.tr.insertText('append', 1),
		);
		const state = createState([
			new Plugin({ filterTransaction: filter, appendTransaction: append }),
		]);
		const dispatch = vi.fn(function (this: GuardedEditorView, transaction) {
			const exit = gate.admit()!;
			try {
				const applied = this.state.applyTransaction(transaction);
				expect(this.state).toBe(state);
				this.dispatch(this.state.tr.insertText('nested', 1));
				this.installDispatchedState(applied.state);
				expect(completed).not.toHaveBeenCalled();
			} finally {
				exit();
			}
		});
		const view = createView(gate, { state, dispatchTransaction: dispatch });
		addView('document', 'view', view);
		view.dispatch(view.state.tr.insertText('root', 1));
		expect(view.state.doc.textContent).toBe('appendroothello');
		expect(dispatch).toHaveBeenCalledTimes(1);
		expect(append).toHaveBeenCalledTimes(1);
		expect(filter).toHaveBeenCalledTimes(1);
		const capture = await pending!;
		expect(capture.views[0].state).toBe(view.state);
		expect(capture.views[0].state).not.toBe(state);
		expect(completed).toHaveBeenCalledTimes(1);
		view.dispatch(view.state.tr.insertText('late', 1));
		expect(dispatch).toHaveBeenCalledTimes(1);
		gate.assertHealthy();
	});

	it('keeps capture pending until every entered operation exits', async () => {
		const { gate, fence, addView } = fixture();
		const { view } = addView();
		const exitRoot = gate.admit()!;
		const exitUpdate = gate.track();
		const completed = vi.fn();
		const pending = fence.confirmDiscard();
		void pending.then(completed);
		exitRoot();
		exitRoot();
		await Promise.resolve();
		await Promise.resolve();
		expect(completed).not.toHaveBeenCalled();
		expect(fence.confirmDiscard()).toBe(pending);
		expect(gate.admit()).toBeNull();
		exitUpdate();
		const capture = await pending;
		expect(completed).toHaveBeenCalledTimes(1);
		expect(capture.views[0].state).toBe(view.state);
		gate.assertHealthy();
	});

	it('captures every view and buffer with frozen records and original state identities despite cleanup', async () => {
		const { fence, gate, editors, tabs, registry, addView } = fixture();
		const first = addView('document', 'first');
		const second = addView('document', 'second');
		const third = addView('other', 'third');
		second.view.dispatch(second.view.state.tr.insertText('different', 1));
		tabs.create('preview', 'preview', { mutable: true });
		tabs.activate('other');
		const states = [first.view.state, second.view.state, third.view.state];
		const liveWindows = tabs.windows;
		const liveEditors = editors.editors;
		const liveItems = registry.items;
		const pending = fence.confirmDiscard();
		first.remove();
		editors.deregister('second');
		tabs.remove('document');
		registry.deregister('editor');
		liveWindows[0].name = 'changed';
		liveWindows.reverse();
		delete liveEditors.third;
		delete liveItems.editor;
		tabs.windows = [];
		editors.editors = {};
		registry.items = {};
		const capture = await pending;
		expect(capture.buffers).toEqual([
			{ id: 'document', name: 'editor' },
			{ id: 'other', name: 'editor' },
			{ id: 'preview', name: 'preview' },
		]);
		expect(capture.views.map(({ viewId, documentId }) => ({ viewId, documentId }))).toEqual([
			{ viewId: 'first', documentId: 'document' },
			{ viewId: 'second', documentId: 'document' },
			{ viewId: 'third', documentId: 'other' },
		]);
		expect(Object.isFrozen(capture)).toBe(true);
		expect(Object.isFrozen(capture.views)).toBe(true);
		expect(Object.isFrozen(capture.buffers)).toBe(true);
		for (const buffer of capture.buffers) {
			expect(Object.isFrozen(buffer)).toBe(true);
		}
		for (const [index, record] of capture.views.entries()) {
			expect(Object.isFrozen(record)).toBe(true);
			expect(record.state).toBe(states[index]);
			expect(Object.isFrozen(record.state)).toBe(false);
		}
		expect(first.view.isDestroyed).toBe(false);
		expect(second.view.isDestroyed).toBe(false);
		expect(third.view.isDestroyed).toBe(false);
		expect(registry.get('editor')).toBe(ProseMirrorView);
		expect(tabs.active).toBe('other');
		gate.assertHealthy();
	});

	it.each(['pending mount', 'orphan', 'destroyed', 'unguarded', 'mismatched gate'] as const)(
		'fails closed for a %s view and retains the rejected promise',
		async (scenario) => {
			const { gate, fence, tabs, editors, addView } = fixture();
			let message = 'unavailable or unowned editor view';
			if (scenario === 'pending mount') {
				tabs.create('editor', 'pending');
				message = 'every editor buffer to be mounted';
			} else if (scenario === 'unguarded') {
				const view = new EditorView(document.createElement('div'), { state: createState() });
				cleanups.push(() => view.destroy());
				tabs.create('editor', 'document');
				editors.register('document', 'Plain', view, 'plain', view.dom);
			} else if (scenario === 'mismatched gate') {
				const view = createView(new EditorMutationGate());
				tabs.create('editor', 'document');
				// Exercise capture's defensive check without registration's earlier gate check.
				editors.editors = {
					foreign: { viewId: 'foreign', documentId: 'document', name: 'Foreign', view },
				};
			} else {
				const { view } = addView();
				if (scenario === 'orphan') {
					tabs.remove('document');
				} else {
					view.destroy();
				}
			}
			const pending = fence.confirmDiscard();
			expect(fence.confirmed).toBe(true);
			await expect(pending).rejects.toThrow(message);
			expect(fence.confirmDiscard()).toBe(pending);
			await expect(fence.confirmDiscard()).rejects.toThrow(message);
			expect(gate.admit()).toBeNull();
			expect(() => gate.assertHealthy()).toThrow(message);
		},
	);

	it.each(['editors', 'tabs', 'registry'] as const)(
		'rejects an unpinned %s owner even with empty membership',
		async (owner) => {
			const owners = fixture();
			const foreignGate = new EditorMutationGate();
			const replacements = {
				editors: new ProseMirrorEditors(foreignGate),
				tabs: createTabs(foreignGate),
				registry: new TabStateRegistry(foreignGate),
			};
			const fence = createWorkspaceDiscardFence({ ...owners, [owner]: replacements[owner] });
			const pending = fence.confirmDiscard();
			// A later confirmation cannot repair ownership at the original cutoff.
			foreignGate.confirm();
			await expect(pending).rejects.toThrow('requires pinned editor, tab and component owners');
			expect(fence.confirmDiscard()).toBe(pending);
			expect(fence.confirmed).toBe(true);
			expect(owners.gate.admit()).toBeNull();
			expect(() => owners.gate.assertHealthy()).toThrow('requires pinned');
		},
	);

	it.each([new Error('subscriber failed'), undefined])(
		'isolates subscriber failure %s and repeats the same rejected promise without releasing views',
		async (failure) => {
			const { gate, fence, addView, editors, tabs } = fixture();
			const { view } = addView();
			gate.subscribe(() => {
				throw failure;
			});
			const notified = vi.fn();
			gate.subscribe(notified);
			const pending = fence.confirmDiscard();
			expect(notified).toHaveBeenCalledTimes(1);
			expect(fence.confirmed).toBe(true);
			await expect(pending).rejects.toBe(failure);
			expect(fence.confirmDiscard()).toBe(pending);
			await expect(fence.confirmDiscard()).rejects.toBe(failure);
			expect(gate.admit()).toBeNull();
			expect(view.isDestroyed).toBe(false);
			expect(view.editable).toBe(false);
			expect(Object.isFrozen(editors.editors)).toBe(true);
			expect(Object.isFrozen(tabs.windows)).toBe(true);
		},
	);
});
