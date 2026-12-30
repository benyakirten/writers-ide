import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { schema } from 'prosemirror-schema-basic';
import { EditorState, Plugin, PluginKey, TextSelection } from 'prosemirror-state';
import { history, undoDepth } from 'prosemirror-history';
import type { WordProcessingSources } from '@writers-ide/word-processing';
import { createFencedWordProcessingService } from '../../../../packages-js/word-processing/src/service.svelte';
import * as services from '../../../../packages-js/word-processing/src/service.svelte';
import type { SvelteFrontendContext } from '@writers-ide/plugins/svelte';
import {
	createWordProcessingFrontendEntry,
	defaultWordProcessingSources,
} from '../../editor/prosemirror/word-processing.svelte';
import { EditorMutationGate } from '../../editor/state/editor-mutation-gate';
import { GuardedEditorView } from '../../editor/prosemirror/view/guarded-editor-view';
import { schema as pageSchema } from '../../editor/prosemirror/view/schema';
import { BarItemRegistry } from '../../editor/state/docking/bar-item-registry.svelte';
import { TabStateRegistry } from '../../editor/state/tabs/tab-state-registry.svelte';
import { createApplicationComponentHost } from '../../plugins/host/application-component-host.svelte';
import {
	BundledApplicationSession,
	createBundledSessionOwner,
} from '../../plugins/bundled/bundled-application-session';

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

async function bundledSessionFixture() {
	const gate = new EditorMutationGate();
	const baselineHistory = history();
	const baselineKey = new PluginKey<{ edits: number }>('fence-session-baseline');
	const baselineState = new Plugin({
		key: baselineKey,
		state: {
			init: () => ({ edits: 0 }),
			apply: (tr, value) => (tr.docChanged ? { edits: value.edits + 1 } : value),
		},
	});
	const baselinePlugins = [baselineHistory, baselineState];
	const paragraph = pageSchema.node('paragraph', null, pageSchema.text('hello'));
	const page = pageSchema.node('page', null, paragraph);
	const state = EditorState.create({
		doc: pageSchema.node('doc', null, page),
		plugins: baselinePlugins,
	});
	const mount = document.createElement('div');
	document.body.append(mount);
	const view = new GuardedEditorView(mount, { state }, gate);
	const entries = [{ viewId: 'session-view', documentId: 'session-doc', name: 'Session', view }];
	const listeners = new Set<() => void>();
	vi.spyOn(defaultWordProcessingSources, 'listViews').mockImplementation(() => entries);
	vi.spyOn(defaultWordProcessingSources, 'activeViewId').mockReturnValue('session-view');
	vi.spyOn(defaultWordProcessingSources, 'subscribe').mockImplementation((listener) => {
		listeners.add(listener);
		return () => {
			listeners.delete(listener);
		};
	});
	const create = services.createFencedWordProcessingService;
	let handle!: ReturnType<typeof create>;
	const factory = vi
		.spyOn(services, 'createFencedWordProcessingService')
		.mockImplementation((sources) => {
			handle = create(sources, gate);
			return handle;
		});
	const bars = new BarItemRegistry();
	const views = new TabStateRegistry();
	const session = new BundledApplicationSession({
		createAssembly: (options) => createApplicationComponentHost({ ...options, bars, views }),
	});
	cleanups.push(async () => {
		try {
			await session.shutdown().catch(() => {});
		} finally {
			view.destroy();
		}
	});
	await drainNotifications();
	expect(factory).toHaveBeenCalledTimes(1);
	expect(session.management.snapshot()).toMatchObject({ unavailable: false, adapterErrors: [] });
	// Basic Menu has already installed its real formatting-shortcut behavior.
	expect(view.state.plugins.length).toBeGreaterThan(baselinePlugins.length);
	const keydown = vi.fn(() => true);
	const behaviorDestroy = vi.fn();
	const rendererDestroy = vi.fn();
	let behaviorSignal!: AbortSignal;
	let rendererSignal!: AbortSignal;
	handle.service.registerBehavior({
		id: 'session-probe',
		name: 'Session probe',
		create(context) {
			behaviorSignal = context.signal;
			return new Plugin({
				props: { handleKeyDown: keydown },
				view: () => ({ destroy: behaviorDestroy }),
			});
		},
	});
	handle.service.registerNodeView({
		id: 'session-renderer',
		name: 'Session renderer',
		nodeType: 'paragraph',
		create(context) {
			rendererSignal = context.signal;
			return () => {
				const dom = document.createElement('p');
				return { dom, contentDOM: dom, destroy: rendererDestroy };
			};
		},
	});
	const edit = view.state.tr.insertText('X', 2);
	edit.setSelection(TextSelection.create(edit.doc, 2));
	view.dispatch(edit);
	view.dispatch(view.state.tr.setStoredMarks([pageSchema.marks.bold.create()]));
	// Renderer installation recreates ProseMirror plugin views before shutdown begins.
	behaviorDestroy.mockClear();
	rendererDestroy.mockClear();
	const before = view.state;
	const managedPlugins = before.plugins.filter((plugin) => !baselinePlugins.includes(plugin));
	function probeKeydown() {
		return view.someProp('handleKeyDown', (handler) =>
			handler(view, new KeyboardEvent('keydown', { key: 'F12' })),
		);
	}
	expect(probeKeydown()).toBe(true);
	expect(keydown).toHaveBeenCalledTimes(1);
	keydown.mockClear();
	function assertPreserved() {
		expect(view.state.schema).toBe(before.schema);
		expect(view.state.doc).toBe(before.doc);
		expect(view.state.selection).toBe(before.selection);
		expect(view.state.storedMarks).toBe(before.storedMarks);
		expect(baselineHistory.getState(view.state)).toBe(baselineHistory.getState(before));
		expect(baselineKey.getState(view.state)).toBe(baselineKey.getState(before));
		expect(undoDepth(view.state)).toBe(undoDepth(before));
		expect(undoDepth(view.state)).toBeGreaterThan(0);
		expect(view.isDestroyed).toBe(false);
		expect(view.dom.isConnected).toBe(true);
		expect(gate.confirmed).toBe(true);
		expect(gate.admit()).toBeNull();
		gate.assertHealthy();
	}
	function assertRetiredButInstalled() {
		expect(view.state).toBe(before);
		for (const plugin of managedPlugins) {
			expect(view.state.plugins).toContain(plugin);
		}
		expect(behaviorSignal.aborted).toBe(true);
		expect(rendererSignal.aborted).toBe(true);
		expect(probeKeydown()).not.toBe(true);
		expect(keydown).not.toHaveBeenCalled();
		expect(behaviorDestroy).not.toHaveBeenCalled();
		expect(rendererDestroy).not.toHaveBeenCalled();
		assertPreserved();
	}
	return {
		gate,
		view,
		session,
		baselinePlugins,
		behaviorDestroy,
		rendererDestroy,
		assertPreserved,
		assertRetiredButInstalled,
	};
}

describe('real bundled session fenced cleanup', () => {
	it.each(['admit', 'track'] as const)(
		'awaits physical behavior and renderer removal behind a held %s exit',
		async (entry) => {
			const f = await bundledSessionFixture();
			const exit = f.gate[entry]()!;
			cleanups.push(exit);
			f.gate.confirm();
			const shutdown = f.session.shutdown();
			expect(f.session.shutdown()).toBe(shutdown);
			const finished = vi.fn();
			const checked = shutdown.then(() => {
				expect(f.view.state.plugins).toEqual(f.baselinePlugins);
				f.assertPreserved();
				expect(f.behaviorDestroy).toHaveBeenCalledTimes(1);
				expect(f.rendererDestroy).toHaveBeenCalledTimes(1);
				finished();
			});
			await drainNotifications();
			expect(finished).not.toHaveBeenCalled();
			f.assertRetiredButInstalled();
			exit();
			await checked;
			expect(finished).toHaveBeenCalledTimes(1);
		},
	);

	it('retains actual updateState cleanup failure in shutdown and poisons replacement leases', async () => {
		const f = await bundledSessionFixture();
		const create = vi.fn(() => f.session);
		const acquire = createBundledSessionOwner(create);
		const lease = await acquire();
		const exit = f.gate.admit()!;
		cleanups.push(exit);
		f.gate.confirm();
		const failure = new Error('Real managed plugin removal failed');
		const update = vi.spyOn(f.view, 'updateState').mockImplementation(() => {
			throw failure;
		});
		cleanups.push(() => update.mockRestore());
		const release = lease.release();
		const shutdown = f.session.shutdown();
		const replacement = acquire();
		const rejectedShutdown = expect(shutdown).rejects.toBe(failure);
		const rejectedRelease = expect(release).rejects.toBe(failure);
		const rejectedReplacement = expect(replacement).rejects.toBe(failure);
		const settled = vi.fn();
		void shutdown.then(settled, settled);
		await drainNotifications();
		expect(settled).not.toHaveBeenCalled();
		expect(update).not.toHaveBeenCalled();
		f.assertRetiredButInstalled();
		exit();
		await Promise.all([rejectedShutdown, rejectedRelease, rejectedReplacement]);
		expect(update).toHaveBeenCalledTimes(1);
		expect(f.session.shutdown()).toBe(shutdown);
		await expect(f.session.shutdown()).rejects.toBe(failure);
		await expect(acquire()).rejects.toBe(failure);
		expect(create).toHaveBeenCalledTimes(1);
		expect(f.session.management.snapshot()).toMatchObject({
			closed: true,
			unavailable: true,
			adapterErrors: [{ placementId: 'workspace', message: failure.message }],
		});
		expect(() => f.session.prepareClose()).toThrow('Plugin session unavailable');
		await drainNotifications();
		expect(update).toHaveBeenCalledTimes(1);
		f.assertRetiredButInstalled();
	});
});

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
