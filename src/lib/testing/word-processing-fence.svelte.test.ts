import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { schema } from 'prosemirror-schema-basic';
import { EditorState, Plugin, TextSelection } from 'prosemirror-state';
import { history, undoDepth } from 'prosemirror-history';
import type { WordProcessingSources } from '@writers-ide/word-processing';
import { createFencedWordProcessingService } from '../../../packages-js/word-processing/src/service.svelte';
import * as services from '../../../packages-js/word-processing/src/service.svelte';
import type { SvelteFrontendContext } from '@writers-ide/plugins/svelte';
import {
	createWordProcessingFrontendEntry,
	defaultWordProcessingSources,
} from '../editor/prosemirror/word-processing.svelte';
import { EditorMutationGate } from '../editor/state/editor-mutation-gate';
import { GuardedEditorView } from '../editor/prosemirror/view/guarded-editor-view';

const cleanups: (() => void | Promise<void>)[] = [];
afterEach(async () => {
	for (const cleanup of cleanups.splice(0).reverse()) {
		await cleanup();
	}
	vi.restoreAllMocks();
	document.body.replaceChildren();
});

function fixture() {
	const gate = new EditorMutationGate();
	const listeners = new Set<() => void>();
	const baseline = history();
	const all: GuardedEditorView[] = [];
	function view() {
		const mount = document.createElement('div');
		document.body.append(mount);
		const state = EditorState.create({
			doc: schema.node('doc', null, schema.node('paragraph', null, schema.text('hello'))),
			plugins: [baseline],
		});
		const result = new GuardedEditorView(mount, { state }, gate);
		all.push(result);
		return result;
	}
	const first = view();
	let entries = $state.raw([{ viewId: 'one', documentId: 'doc', name: 'One', view: first }]);
	const report = vi.fn();
	const sources: WordProcessingSources = {
		listViews: () => entries,
		activeViewId: () => 'one',
		subscribe(listener) {
			listeners.add(listener);
			return () => {
				listeners.delete(listener);
			};
		},
		reportBehaviorError: report,
	};
	const unsubscribe = vi.fn();
	const control = {
		get confirmed() {
			return gate.confirmed;
		},
		subscribe(listener: () => void) {
			const stop = gate.subscribe(listener);
			return () => {
				unsubscribe();
				stop();
			};
		},
		whenIdle: vi.fn(() => gate.whenIdle()),
	};
	const handle = createFencedWordProcessingService(sources, control);
	cleanups.push(async () => {
		handle.service.dispose();
		try {
			await handle.whenCleanupSettled();
		} finally {
			for (const editor of all) {
				editor.destroy();
			}
		}
	});
	function emit() {
		for (const listener of [...listeners]) {
			listener();
		}
	}
	function add() {
		const second = view();
		entries = [...entries, { viewId: 'two', documentId: 'doc', name: 'Two', view: second }];
		emit();
		return second;
	}
	return { ...handle, gate, control, sources, first, baseline, report, emit, add, unsubscribe };
}

async function drainNotifications() {
	flushSync();
	for (let i = 0; i < 8; i++) {
		await Promise.resolve();
	}
}

describe('private fenced word-processing reconciliation', () => {
	it('uses private coordination only for the default application source identity', () => {
		const factory = vi.spyOn(services, 'createFencedWordProcessingService');
		const context = {
			own(dispose: () => void) {
				cleanups.push(dispose);
			},
			apis: { provide: vi.fn() },
		} as unknown as SvelteFrontendContext;
		createWordProcessingFrontendEntry().activate(context);
		expect(factory).toHaveBeenCalledTimes(1);
		createWordProcessingFrontendEntry({ ...defaultWordProcessingSources }).activate(context);
		expect(factory).toHaveBeenCalledTimes(1);
	});

	it('rechecks cutoff after the final source freshness callback before installing a stage', async () => {
		const f = fixture();
		const before = f.first.state;
		const read = f.sources.listViews;
		let staged = false;
		let checks = 0;
		vi.spyOn(f.sources, 'listViews').mockImplementation(() => {
			if (staged) {
				checks++;
				if (checks === 3) {
					f.gate.confirm();
				}
			}
			return read();
		});
		f.service.registerBehavior({
			id: 'freshness',
			name: 'Freshness',
			create: () =>
				new Plugin({
					state: {
						init: () => {
							staged = true;
							return {};
						},
						apply: (_tr, value) => value,
					},
				}),
		});
		await drainNotifications();
		expect(f.gate.confirmed).toBe(true);
		expect(f.first.state).toBe(before);
		expect(f.report).not.toHaveBeenCalled();
		f.gate.assertHealthy();
	});

	it('retains physical-removal failures for internal awaiting without retries or unrelated quarantine', async () => {
		const f = fixture();
		f.service.registerBehavior({ id: 'survivor', name: 'Survivor', create: () => new Plugin({}) });
		const release = f.service.registerBehavior({
			id: 'removed',
			name: 'Removed',
			create: () => new Plugin({}),
		});
		f.gate.confirm();
		const failure = new Error('physical removal failed');
		const install = vi.spyOn(f.first, 'updateState').mockImplementation(() => {
			throw failure;
		});
		release();
		await expect(f.whenCleanupSettled()).rejects.toBe(failure);
		await drainNotifications();
		expect(install).toHaveBeenCalledTimes(1);
		expect(f.service.behaviors()).toMatchObject([{ id: 'survivor', status: 'active' }]);
		expect(f.report).not.toHaveBeenCalled();
		install.mockRestore();
		await expect(f.whenCleanupSettled()).rejects.toBe(failure);
		const cleanup = cleanups.pop()!;
		cleanups.push(async () => {
			await expect(cleanup()).rejects.toBe(failure);
		});
	});
	it('suspends a queued addition without running its factory, retrying or quarantining it', async () => {
		const f = fixture();
		const create = vi.fn(() => new Plugin({}));
		f.service.registerBehavior({ id: 'pending', name: 'Pending', views: ['two'], create });
		const second = f.add();
		flushSync();
		f.gate.confirm();
		const queued = vi.spyOn(globalThis, 'queueMicrotask');
		for (let i = 0; i < 5; i++) {
			f.emit();
		}
		await drainNotifications();
		expect(create).not.toHaveBeenCalled();
		expect(second.state.plugins).toEqual([f.baseline]);
		expect(f.service.behaviors()[0].status).toBe('active');
		expect(f.report).not.toHaveBeenCalled();
		const managerTasks = queued.mock.calls.filter(
			([callback]) => callback.name === 'runScheduledSync',
		);
		expect(managerTasks).toHaveLength(0);
		expect(f.control.whenIdle).not.toHaveBeenCalled();
		f.gate.assertHealthy();
	});

	it('stops reentrant factory creation before state initialization or the next view factory', async () => {
		const f = fixture();
		const second = f.add();
		const init = vi.fn(() => ({}));
		const create = vi.fn(() => {
			f.gate.confirm();
			return new Plugin({ state: { init, apply: (_tr, value) => value } });
		});
		const release = f.service.registerBehavior({ id: 'cutoff', name: 'Cutoff', create });
		await drainNotifications();
		expect(create).toHaveBeenCalledTimes(1);
		expect(init).not.toHaveBeenCalled();
		expect(f.first.state.plugins).toEqual([f.baseline]);
		expect(second.state.plugins).toEqual([f.baseline]);
		release();
		await f.whenCleanupSettled();
		expect(f.report).not.toHaveBeenCalled();
		f.gate.assertHealthy();
	});

	it('drops a stage when confirmation occurs inside plugin state initialization', async () => {
		const f = fixture();
		const before = f.first.state;
		const init = vi.fn(() => {
			f.gate.confirm();
			return {};
		});
		f.service.registerBehavior({
			id: 'staged',
			name: 'Staged',
			create: () => new Plugin({ state: { init, apply: (_tr, value) => value } }),
		});
		await drainNotifications();
		expect(init).toHaveBeenCalledTimes(1);
		expect(f.first.state).toBe(before);
		expect(f.service.behaviors()[0].status).toBe('active');
		expect(f.report).not.toHaveBeenCalled();
		f.gate.assertHealthy();
	});

	it('retains the entered view install but does not install the next view after reentrant cutoff', async () => {
		const f = fixture();
		const second = f.add();
		const setup = vi.fn(() => {
			f.gate.confirm();
			return {};
		});
		const release = f.service.registerBehavior({
			id: 'install',
			name: 'Install',
			create: () => new Plugin({ view: setup }),
		});
		expect(setup).toHaveBeenCalledTimes(1);
		expect(f.first.state.plugins).toHaveLength(2);
		expect(second.state.plugins).toEqual([f.baseline]);
		release();
		await f.whenCleanupSettled();
		expect(f.first.state.plugins).toEqual([f.baseline]);
		expect(f.report).not.toHaveBeenCalled();
		f.gate.assertHealthy();
	});

	it('removes only retired installed plugins while another addition is pending, preserving history and survivor state', async () => {
		const f = fixture();
		const survivor = new Plugin({ state: { init: () => ({}), apply: (_tr, value) => value } });
		f.service.registerBehavior({
			id: 'survivor',
			name: 'Survivor',
			views: ['one'],
			create: () => survivor,
		});
		const release = f.service.registerBehavior({
			id: 'removed',
			name: 'Removed',
			views: ['one'],
			create: () => new Plugin({}),
		});
		const pending = vi.fn(() => new Plugin({}));
		f.service.registerBehavior({ id: 'pending', name: 'Pending', views: ['two'], create: pending });
		const edit = f.first.state.tr.insertText('X', 1);
		edit.setSelection(TextSelection.create(edit.doc, 1));
		f.first.dispatch(edit);
		f.first.dispatch(f.first.state.tr.setStoredMarks([schema.marks.strong.create()]));
		const before = f.first.state;
		const survivorPlugin = before.plugins[0];
		const second = f.add();
		f.gate.confirm();
		release();
		await f.whenCleanupSettled();
		expect(pending).not.toHaveBeenCalled();
		expect(second.state.plugins).toEqual([f.baseline]);
		expect(f.first.state.plugins).toEqual([survivorPlugin, f.baseline]);
		expect(f.first.state.doc).toBe(before.doc);
		expect(f.first.state.selection).toBe(before.selection);
		expect(f.first.state.storedMarks).toBe(before.storedMarks);
		expect(survivor.getState(f.first.state)).toBe(survivor.getState(before));
		expect(f.baseline.getState(f.first.state)).toBe(f.baseline.getState(before));
		expect(undoDepth(f.first.state)).toBe(undoDepth(before));
		expect(f.report).not.toHaveBeenCalled();
		f.gate.assertHealthy();
	});

	it('defers disposal physical removal behind one idle wait without polling or changing public disposal', async () => {
		const f = fixture();
		const destroy = vi.fn();
		let signal!: AbortSignal;
		f.service.registerBehavior({
			id: 'installed',
			name: 'Installed',
			create(context) {
				signal = context.signal;
				return new Plugin({ view: () => ({ destroy }) });
			},
		});
		await drainNotifications();
		const exit = f.gate.admit()!;
		cleanups.push(exit);
		f.gate.confirm();
		expect(f.service.dispose()).toBeUndefined();
		expect(signal.aborted).toBe(true);
		expect(f.unsubscribe).toHaveBeenCalledTimes(1);
		expect(f.first.state.plugins).toHaveLength(2);
		const finished = vi.fn();
		const waiting = f.whenCleanupSettled().then(finished);
		const queued = vi.spyOn(globalThis, 'queueMicrotask');
		for (let i = 0; i < 5; i++) {
			f.emit();
		}
		await drainNotifications();
		expect(finished).not.toHaveBeenCalled();
		expect(f.control.whenIdle).toHaveBeenCalledTimes(1);
		const managerTasks = queued.mock.calls.filter(
			([callback]) => callback.name === 'runScheduledSync',
		);
		expect(managerTasks).toHaveLength(0);
		expect(destroy).not.toHaveBeenCalled();
		exit();
		await waiting;
		expect(destroy).toHaveBeenCalledTimes(1);
		expect(f.first.state.plugins).toEqual([f.baseline]);
		expect(f.first.isDestroyed).toBe(false);
		expect(f.report).not.toHaveBeenCalled();
		f.gate.assertHealthy();
	});

	it('uses the same retirement path for renderer cleanup without admitting a queued renderer factory', async () => {
		const f = fixture();
		const create = vi.fn(() => () => ({ dom: document.createElement('p') }));
		const release = f.service.registerNodeView({
			id: 'renderer',
			name: 'Renderer',
			nodeType: 'paragraph',
			views: ['one'],
			create,
		});
		const pending = vi.fn(() => () => ({ dom: document.createElement('p') }));
		f.service.registerNodeView({
			id: 'pending-renderer',
			name: 'Pending renderer',
			nodeType: 'paragraph',
			views: ['two'],
			create: pending,
		});
		f.add();
		f.gate.confirm();
		release();
		await f.whenCleanupSettled();
		expect(create).toHaveBeenCalledTimes(1);
		expect(pending).not.toHaveBeenCalled();
		expect(f.first.state.plugins).toEqual([f.baseline]);
		expect(f.report).not.toHaveBeenCalled();
		f.gate.assertHealthy();
	});
});
