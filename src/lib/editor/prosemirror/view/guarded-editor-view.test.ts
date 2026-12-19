import { afterEach, describe, expect, it, vi } from 'vitest';
import { EditorState, Plugin, PluginKey, TextSelection } from 'prosemirror-state';
import { history, undoDepth } from 'prosemirror-history';
import { createWordProcessingService } from '@writers-ide/word-processing';
import { EditorMutationGate, editorMutationGate } from '../../state/editor-mutation-gate';
import { GuardedEditorView } from './guarded-editor-view';
import { createView, TransactionHandlerRegistry } from './editor';
import Editors from '../prose-mirror-editor.svelte';
import { schema } from './schema';

const cleanups: (() => void)[] = [];
afterEach(() => {
	for (const cleanup of cleanups.splice(0).reverse()) {
		cleanup();
	}
	vi.restoreAllMocks();
	document.body.replaceChildren();
});

function createState(plugins: Plugin[] = []) {
	const paragraph = schema.node('paragraph', null, schema.text('hello'));
	const page = schema.node('page', { index: 0 }, paragraph);
	return EditorState.create({ doc: schema.node('doc', null, page), plugins });
}

function fixture(plugins: Plugin[] = []) {
	const gate = new EditorMutationGate();
	const mount = document.createElement('div');
	document.body.append(mount);
	const view = new GuardedEditorView(mount, { state: createState(plugins) }, gate);
	cleanups.push(() => view.destroy());
	return { gate, view };
}

describe('EditorMutationGate', () => {
	it('latches before notifying, isolates failures and retains even an undefined first failure', () => {
		const gate = new EditorMutationGate();
		const called = vi.fn();
		const removed = vi.fn();
		gate.subscribe(() => {
			expect(gate.confirmed).toBe(true);
			expect(gate.admit()).toBeNull();
			throw undefined;
		});
		gate.subscribe(called);
		const unsubscribe = gate.subscribe(removed);
		unsubscribe();
		gate.confirm();
		gate.confirm();
		gate.fail(new Error('later'));
		expect(called).toHaveBeenCalledTimes(1);
		expect(removed).not.toHaveBeenCalled();
		const immediate = vi.fn();
		gate.subscribe(immediate);
		expect(immediate).toHaveBeenCalledTimes(1);
		let thrown = false;
		try {
			gate.assertHealthy();
		} catch (error) {
			thrown = true;
			expect(error).toBeUndefined();
		}
		expect(thrown).toBe(true);
	});

	it('waits for all entered work and idempotent exits without reopening admission', async () => {
		const gate = new EditorMutationGate();
		const rootExit = gate.admit()!;
		const updateExit = gate.track();
		const idle = vi.fn();
		const pending = gate.whenIdle().then(idle);
		gate.confirm();
		rootExit();
		rootExit();
		await Promise.resolve();
		expect(idle).not.toHaveBeenCalled();
		updateExit();
		await pending;
		expect(idle).toHaveBeenCalledTimes(1);
		const cleanupExit = gate.track();
		expect(gate.admit()).toBeNull();
		cleanupExit();
		await gate.whenIdle();
		gate.assertHealthy();
	});
});

describe('createView mount admission', () => {
	it('rejects a mount after cutoff before constructing or registering a view', () => {
		vi.spyOn(editorMutationGate, 'confirmed', 'get').mockReturnValue(true);
		const subscribe = vi.spyOn(editorMutationGate, 'subscribe');
		const register = vi.spyOn(Editors, 'register');
		const mount = document.createElement('div');
		expect(() => createView('late-mount', 'Late mount', createState().doc, mount)).toThrow(
			'creation rejected after discard confirmation',
		);
		expect(mount.childNodes).toHaveLength(0);
		expect(subscribe).not.toHaveBeenCalled();
		expect(register).not.toHaveBeenCalled();
	});

	it('destroys only the newly constructed view when registration throws', () => {
		const existing = fixture().view;
		const failure = new Error('registration failed');
		let created: GuardedEditorView | undefined;
		vi.spyOn(Editors, 'register').mockImplementation((_id, _name, view) => {
			created = view as GuardedEditorView;
			throw failure;
		});
		const mount = document.createElement('div');
		expect(() => createView('failed-mount', 'Failed mount', createState().doc, mount)).toThrow(
			failure,
		);
		expect(created).toBeInstanceOf(GuardedEditorView);
		expect(created!.isDestroyed).toBe(true);
		expect(mount.childNodes).toHaveLength(0);
		expect(existing.isDestroyed).toBe(false);
	});
});

describe('GuardedEditorView', () => {
	it('allows plugin-view setup to dispatch before the subclass constructor returns', () => {
		let initialized = false;
		const plugin = new Plugin({
			view(view) {
				if (!initialized) {
					initialized = true;
					view.dispatch(view.state.tr.insertText('setup', 2));
				}
				return {};
			},
		});
		const { view, gate } = fixture([plugin]);
		expect(view.state.doc.textContent).toBe('setuphello');
		gate.assertHealthy();
	});

	it('skips gate subscription and dispatch setup when a plugin destroys the view during construction', () => {
		const gate = new EditorMutationGate();
		const subscribe = vi.spyOn(gate, 'subscribe');
		const mount = document.createElement('div');
		const teardown = vi.fn((view: GuardedEditorView) => {
			const dispatch = view.dispatch;
			view.destroy();
			expect(view.isDestroyed).toBe(true);
			return dispatch;
		});
		const plugin = new Plugin({
			view(view) {
				teardown(view as GuardedEditorView);
				return {};
			},
		});
		const view = new GuardedEditorView(mount, { state: createState([plugin]) }, gate);
		expect(teardown).toHaveBeenCalledExactlyOnceWith(view);
		expect(view.isDestroyed).toBe(true);
		expect(view.dispatch).toBe(teardown.mock.results[0].value);
		expect(subscribe).not.toHaveBeenCalled();
		expect(mount.childNodes).toHaveLength(0);
		gate.confirm();
		gate.assertHealthy();
	});

	it('leaves ordinary dispatch, direct updates and props editable behavior intact before cutoff', () => {
		const { view, gate } = fixture();
		view.dispatch(view.state.tr.insertText('X', 2));
		expect(view.state.doc.textContent).toBe('Xhello');
		view.updateState(view.state.apply(view.state.tr.insertText('Y', 2)));
		view.update({ ...view.props, state: view.state.apply(view.state.tr.insertText('Z', 2)) });
		view.setProps({ state: view.state.apply(view.state.tr.insertText('W', 2)) });
		expect(view.state.doc.textContent).toBe('WZYXhello');
		view.setProps({ editable: () => false });
		expect(view.editable).toBe(false);
		view.setProps({ editable: () => true });
		expect(view.editable).toBe(true);
		gate.assertHealthy();
	});

	it.each(['updateState', 'update', 'setProps'] as const)(
		'rejects direct %s document, selection, marks, history and plugin changes',
		(method) => {
			const historyPlugin = history();
			const keyed = new Plugin({
				key: new PluginKey('keyed'),
				state: { init: () => ({}), apply: (_tr, value) => value },
			});
			const { gate, view } = fixture([historyPlugin, keyed]);
			view.dispatch(view.state.tr.insertText('X', 2));
			const before = view.state;
			const equalDoc = schema.nodeFromJSON(before.doc.toJSON());
			const replacement = new Plugin({ key: keyed.spec.key });
			const changedHistory = EditorState.create({
				doc: before.doc,
				selection: before.selection,
				plugins: before.plugins,
			});
			const candidates = [
				before.apply(before.tr.insertText('blocked', 2)),
				before.apply(before.tr.setSelection(TextSelection.create(before.doc, 3))),
				before.apply(before.tr.setStoredMarks([schema.marks.bold.create()])),
				EditorState.create({ doc: equalDoc, plugins: before.plugins }),
				changedHistory,
				before.reconfigure({ plugins: [...before.plugins, new Plugin({})] }),
				before.reconfigure({ plugins: [historyPlugin, replacement] }),
				before.reconfigure({ plugins: [keyed, historyPlugin] }),
				before.reconfigure({ plugins: [keyed] }),
				before.reconfigure({ plugins: [historyPlugin] }),
				before.reconfigure({ plugins: [] }),
			];
			gate.confirm();
			for (const state of candidates) {
				const install = () => {
					if (method === 'updateState') {
						view.updateState(state);
					} else if (method === 'update') {
						view.update({ ...view.props, state });
					} else {
						view.setProps({ state });
					}
				};
				expect(install).toThrow('rejected after discard');
				expect(view.state).toBe(before);
			}
			expect(() => gate.assertHealthy()).toThrow('rejected after discard');
		},
	);

	it('allows removal with identical surviving keyed state and blocks plugin-view callback dispatch', async () => {
		let armed = false;
		const callback = vi.fn();
		const survivor = new Plugin({
			view(view) {
				if (armed) {
					callback();
					view.dispatch(view.state.tr.insertText('setup', 2));
				}
				return {
					destroy() {
						if (armed) {
							view.dispatch(view.state.tr.insertText('destroy', 2));
						}
					},
				};
			},
		});
		const removed = new Plugin({});
		const historyPlugin = history();
		const { view, gate } = fixture([historyPlugin, survivor]);
		view.updateState(view.state.reconfigure({ plugins: [...view.state.plugins, removed] }));
		view.dispatch(view.state.tr.insertText('X', 2));
		const before = view.state;
		const depth = undoDepth(before);
		gate.confirm();
		armed = true;
		const cleanup = before.reconfigure({ plugins: [historyPlugin, survivor] });
		view.updateState(cleanup);
		expect(callback).toHaveBeenCalledTimes(1);
		expect(view.state).toBe(cleanup);
		expect(view.state.doc).toBe(before.doc);
		expect(view.state.selection).toBe(before.selection);
		expect(view.state.storedMarks).toBe(before.storedMarks);
		expect(historyPlugin.getState(view.state)).toBe(historyPlugin.getState(before));
		expect(undoDepth(view.state)).toBe(depth);
		await gate.whenIdle();
		gate.assertHealthy();
	});

	it('exposes readonly live provider snapshots immediately and rejects provider edits', () => {
		const { view, gate } = fixture();
		const service = createWordProcessingService({
			listViews: () => [{ viewId: 'view', documentId: 'doc', name: 'Test', view }],
			activeViewId: () => 'view',
			subscribe: () => () => {},
		});
		cleanups.push(() => service.dispose());
		expect(service.snapshot().views[0].editable).toBe(true);
		gate.confirm();
		const target = service.snapshot().views[0];
		expect(Reflect.has(view, 'installDispatchedState')).toBe(false);
		expect(target.editable).toBe(false);
		const edit = vi.fn();
		expect(service.edit(target, edit)).toEqual({ ok: false, reason: 'readonly' });
		expect(edit).not.toHaveBeenCalled();
	});

	it('guards direct prop plugins and does not restore editability through later props', async () => {
		const direct = new Plugin({ props: { attributes: { 'data-test': 'direct' } } });
		const { view, gate } = fixture();
		view.setProps({ plugins: [direct] });
		gate.confirm();
		expect(view.editable).toBe(false);
		view.setProps({ editable: () => true, plugins: [] });
		expect(view.editable).toBe(false);
		expect(() => view.setProps({ plugins: [direct] })).toThrow('rejected after discard');
		await gate.whenIdle();
		expect(view.dom.contentEditable).not.toBe('true');
	});

	it.each(['update', 'setProps'] as const)(
		'guards dispatchTransaction callbacks replaced through %s, including direct prop calls',
		(method) => {
			const { view, gate } = fixture();
			const before = view.state;
			const transaction = before.tr.insertText('blocked', 2);
			const callback = vi.fn(function (this: unknown, received) {
				expect(this).toBe(view);
				expect(received).toBe(transaction);
			});
			function replaceDispatch() {
				if (method === 'update') {
					view.update({ ...view.props, dispatchTransaction: callback });
				} else {
					view.setProps({ dispatchTransaction: callback });
				}
			}
			replaceDispatch();
			view.dispatch(transaction);
			expect(callback).toHaveBeenCalledTimes(1);
			callback.mockClear();
			const retained = view.props.dispatchTransaction!;
			gate.confirm();
			replaceDispatch();
			view.dispatch(transaction);
			view.props.dispatchTransaction!.call(view, transaction);
			retained.call(view, transaction);
			expect(callback).not.toHaveBeenCalled();
			expect(view.state).toBe(before);
			gate.assertHealthy();
		},
	);

	it('finishes an entered direct update before idle and does not authorize nested direct changes', async () => {
		let confirm = false;

		let idleReached = false;
		const plugin = new Plugin({
			view: () => ({
				update(view) {
					if (!confirm) {
						return;
					}
					confirm = false;
					gate.confirm();
					void gate.whenIdle().then(() => {
						idleReached = true;
					});
					expect(view.editable).toBe(false);
					expect(idleReached).toBe(false);
					expect(() =>
						view.updateState(view.state.apply(view.state.tr.insertText('nested', 2))),
					).toThrow();
				},
			}),
		});
		const f = fixture([plugin]);
		const gate = f.gate;
		confirm = true;
		const next = f.view.state.apply(f.view.state.tr.insertText('accepted', 2));
		f.view.updateState(next);
		expect(f.view.state).toBe(next);
		await gate.whenIdle();
		expect(idleReached).toBe(true);
	});

	it('finishes a production root and its appends across reentrant confirmation, then rejects roots before handlers', async () => {
		const gate = new EditorMutationGate();
		vi.spyOn(editorMutationGate, 'confirmed', 'get').mockImplementation(() => gate.confirmed);
		vi.spyOn(editorMutationGate, 'subscribe').mockImplementation(gate.subscribe.bind(gate));
		vi.spyOn(editorMutationGate, 'admit').mockImplementation(gate.admit.bind(gate));
		vi.spyOn(editorMutationGate, 'track').mockImplementation(gate.track.bind(gate));
		vi.spyOn(editorMutationGate, 'whenIdle').mockImplementation(gate.whenIdle.bind(gate));
		vi.spyOn(editorMutationGate, 'fail').mockImplementation(gate.fail.bind(gate));
		let view!: GuardedEditorView;
		vi.spyOn(Editors, 'register').mockImplementation((_id, _name, editor) => {
			view = editor as GuardedEditorView;
			return () => editor.destroy();
		});
		const mount = document.createElement('div');
		document.body.append(mount);
		cleanups.push(createView('guard-test', 'Guard', createState().doc, mount));
		const append = vi.fn((_transactions, _old, state: EditorState) =>
			state.tr.insertText('append', 2),
		);
		const appender = new Plugin({ appendTransaction: append });
		view.updateState(view.state.reconfigure({ plugins: [...view.state.plugins, appender] }));
		const handler = vi.fn((_view, tr) => {
			gate.confirm();
			expect(view.editable).toBe(false);
			view.dispatch(view.state.tr.insertText('nested', 2));
			return tr;
		});
		TransactionHandlerRegistry.add('guard-test', handler);
		cleanups.push(() => {
			TransactionHandlerRegistry.delete('guard-test');
		});
		view.dispatch(view.state.tr.insertText('root', 2));
		expect(view.state.doc.textContent).toBe('appendroothello');
		expect(append).toHaveBeenCalledTimes(1);
		const accepted = view.state;
		view.dispatch(view.state.tr.insertText('late', 2));
		view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, 3)));
		expect(view.state).toBe(accepted);
		expect(handler).toHaveBeenCalledTimes(1);
		expect(append).toHaveBeenCalledTimes(1);
		await gate.whenIdle();
		expect(view.editable).toBe(false);
		gate.assertHealthy();
	});
});
