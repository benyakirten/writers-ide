import { Schema, type Node } from 'prosemirror-model';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createCaptureState } from '../../../../src/lib/editor/local-project/capture-state';
import { encoder, type Mode } from '../capture/wire';
import { createConsumer } from './consumer';
import type { Control, Receive } from './control';
import { createDisplay, type Totals } from './display';
import { captureEditor } from './editor';
import { countCheckpoints } from './checkpoints';

const token = (n: number) => n.toString(16).padStart(32, '0');
const ack = { v: 1, result: null };
let serial = 0;
const fresh = () => token(++serial);
const chapters = Array.from({ length: 100 }, (_, i) => ({
	id: token(i + 1),
	title: `Chapter ${i + 1}`,
}));
const outline = { commit: 'a'.repeat(40), title: 'Manuscript', chapters };
const blank = { id: token(101), title: 'Chapter 101' };
const schema = new Schema({
	nodes: { doc: { content: 'paragraph+' }, paragraph: { content: 'text*' }, text: {} },
});
const binary = (result: unknown) => encoder.encode(JSON.stringify({ v: 1, result })).buffer;
const stalled = () => new Promise<never>(() => {});

beforeEach(() => {
	serial = 1000;
	vi.useFakeTimers();
});
afterEach(() => {
	vi.useRealTimers();
});

// Simulate only the host's routing and frozen storage. Both adapters use their real codecs.
async function setup(automatic = false, completed?: (mode: Mode, total: number) => void) {
	let recording: Promise<void> | undefined;
	const state = createCaptureState(outline, (run) => (recording ? recording.then(run) : run()));
	const credential = fresh();
	const editorSession = fresh();
	const consumerSession = fresh();
	let position = fresh();
	const opening = () => ({ state, positionId: position, signal: state.signal });
	let hint: Receive;
	let deliver: Receive;
	let visible: Totals = {};

	const events: string[] = [];
	const totals: number[] = [];
	const reads: string[] = [];
	const dirty: Mode[][] = [];
	const modes: Mode[] = [];
	const outlines: (typeof chapters)[] = [];
	const holds = new Map<string, Promise<unknown>>();
	let requestId = '';
	let passId = '';
	let attemptId = '';
	let mode: Mode = 'live';
	const recorded = new Map(chapters.map(({ id, title }) => [id, title]));
	let recordedChapters = chapters;
	let frozenChapters = chapters;
	let frozen = new Map<string, string>();
	let uploads: string[] = [];
	let pending: Record<string, unknown> = {};
	const versions = new Map<string, string>();
	function version(key: string) {
		const identity = `${mode}:${key}:${text(key)}`;
		const existing = versions.get(identity);
		if (existing) {
			return existing;
		}
		const value = fresh();
		versions.set(identity, value);
		return value;
	}
	let disposed = false;
	function bodies(text: string) {
		const paragraph = schema.node('paragraph', null, schema.text(text));
		return new Map([[token(42), schema.node('doc', null, paragraph)]]);
	}
	function edit(text: string) {
		state.accept(recordedChapters, bodies(text));
	}
	function submit(text: string) {
		const through = state.submit(bodies(text), []);
		state.transition('recording');
		const reply = Promise.withResolvers<void>();
		recording = reply.promise;
		return () => {
			position = fresh();
			recorded.set(token(42), text);
			state.confirm(through, outline.commit, recordedChapters);
			recording = undefined;
			reply.resolve();
		};
	}
	function confirm(text: string) {
		const apply = submit(text);
		apply();
	}
	function recordOutline(next: typeof chapters, edits = new Map<string, Node>()) {
		state.accept(next, edits);
		const through = state.submit(edits, []);
		state.transition('recording');
		position = fresh();
		recordedChapters = next;
		for (const [id, doc] of edits) {
			recorded.set(id, doc.textContent);
		}
		state.confirm(through, outline.commit, next);
	}
	function move(text?: string, next = recordedChapters, commit = outline.commit) {
		state.transition('moving');
		if (text !== undefined) {
			recorded.set(token(42), text);
		}
		recordedChapters = next;
		position = fresh();
		state.visit({ ...outline, commit, chapters: next });
	}
	const sendDisplay: Control = async (raw, receive) => {
		const message = JSON.parse(raw);
		expect(message.credential).toBeUndefined();
		if (receive) {
			deliver = receive;
		} else if (message.op === 'dirty') {
			dirty.push(message.modes);
			if (automatic) {
				await hint({ v: 1, deliveryId: fresh(), modes: message.modes });
			}
		} else {
			expect(message.passId).toBe(passId);
			events.push(message.outcome);
		}
		return holds.get(message.op) ?? ack;
	};
	const display = createDisplay(editorSession, opening, sendDisplay, (value) => {
		visible = value;
	});
	await display.bind();
	const capture = captureEditor(
		editorSession,
		opening,
		async (input) => {
			if (typeof input === 'string') {
				const message = JSON.parse(input);
				if (message.op === 'pin') {
					expect(message.positionId).toBe(position);
					frozen = new Map(recorded);
					frozenChapters = recordedChapters;
				}
				return ack;
			}
			const stream = new DataView(input.buffer).getUint16(18);
			const data = JSON.parse(new TextDecoder().decode(input.subarray(32)));
			if (stream === 0) {
				frozenChapters = data.outline ?? frozenChapters;
				uploads = data.edits;
			} else {
				const doc = schema.nodeFromJSON(data);
				frozen.set(uploads[stream - 1], doc.textContent);
			}
			return { v: 1, result: { attemptId, stream, nextOffset: input.length - 32 } };
		},
		display,
	);

	const sendCounter: Control = async (raw, receive) => {
		const message = JSON.parse(raw);
		expect(message.credential).toBe(credential);
		events.push(message.op);
		if (receive) {
			hint = receive;
			if (automatic) {
				await hint({ v: 1, deliveryId: fresh(), modes: ['live', 'recorded'] });
			}
		} else if (message.op === 'begin') {
			mode = message.freshness;
			modes.push(mode);
			requestId = message.requestId;
			passId = fresh();
			disposed = false;
			await holds.get('begin');
			return { v: 1, result: { passId } };
		} else if (message.op === 'complete') {
			expect(disposed).toBe(true);
			expect(message.passId).toBe(passId);
			totals.push(message.total);
			pending = {
				v: 1,
				deliveryId: fresh(),
				attemptId,
				passId,
				freshness: mode,
				total: message.total,
			};
			await holds.get('complete');
			await deliver(pending);
			await holds.get('completionAck');
			return ack;
		}
		return holds.get(message.op) ?? ack;
	};
	function text(key: string) {
		const body = frozen.get(key);
		if (body === undefined) {
			throw new Error(`Missing chapter ${key}`);
		}
		return body;
	}
	async function invoke(_route: string, raw: string) {
		const message = JSON.parse(raw);
		const { op, chapterId } = message;
		events.push(op);
		if (op === 'snapshotContent') {
			expect(message.requestId).toBe(requestId);
			attemptId = fresh();
			await capture({ v: 1, attemptId, freshness: mode });
			outlines.push(frozenChapters);
			const entries = frozenChapters.map((chapter) => ({
				...chapter,
				contentVersion: version(chapter.id),
			}));
			return binary({
				snapshotId: fresh(),
				freshness: mode,
				version: 'version',
				title: outline.title,
				chapters: entries,
			});
		}
		if (op === 'readContent') {
			reads.push(chapterId);
			await (holds.get(chapterId) ?? holds.get(op));
			const body = text(chapterId);
			const runs = body ? [{ text: body, bold: false, italic: false }] : [];
			return binary([{ kind: 'paragraph', runs }]);
		}
		if (op === 'disposeContent') {
			disposed = true;
		}
		return holds.get(op) ?? ack;
	}
	const consumer = createConsumer(
		consumerSession,
		credential,
		sendCounter,
		invoke,
		() => {},
		async () => {},
		completed,
	);
	await consumer.bind();
	const schedule = (...modes: Mode[]) => hint({ v: 1, deliveryId: fresh(), modes });
	return {
		consumer,
		display,
		events,
		reads,
		totals,
		dirty,
		modes,
		outlines,
		holds,
		state,
		edit,
		submit,
		confirm,
		recordOutline,
		move,
		schedule,
		visible: () => visible,
		delivery: () => pending,
		receive: (message: unknown) => deliver(message),
	};
}

const settle = () => vi.advanceTimersByTimeAsync(0);

it('waits for both complete replies without stopping the consumer', async () => {
	const counts = countCheckpoints();
	const held = Promise.withResolvers<void>();
	const h = await setup(true, (mode, total) => {
		counts.acknowledge(mode, total);
		if (mode === 'live') {
			h.holds.set('completionAck', held.promise);
		}
	});
	let reported = false;
	const report = counts.through('initial', h.consumer.signal).then(() => {
		reported = true;
	});
	await settle();
	expect(h.visible()).toEqual({ live: 200, recorded: 200 });
	expect(reported).toBe(false);
	held.resolve();
	await report;
	expect(reported).toBe(true);
	expect(h.consumer.signal.aborted).toBe(false);
});

it('coalesces an immediately submitted outline change with its delayed confirmation', async () => {
	const h = await setup();
	const renamed = chapters.with(41, { ...chapters[41], title: 'Revised chapter' });
	const edits = new Map<string, Node>();
	h.state.accept(renamed, edits);
	const through = h.state.submit(edits, []);
	await settle();
	expect(h.dirty).toEqual([]);
	h.state.transition('recording');
	await settle();
	expect(h.dirty).toEqual([]);
	h.state.confirm(through, outline.commit, renamed);
	await settle();
	expect(h.dirty).toEqual([['live', 'recorded']]);
});

it('counts overlapping edits and follows both revisions, outline changes and Add history', async () => {
	const counts = countCheckpoints();
	let previous = 0;
	const h = await setup(true, (mode, total) => {
		const reads = h.reads.length;
		counts.acknowledge(mode, total, reads - previous);
		previous = reads;
	});
	const { signal } = h.consumer;
	await counts.through('initial', signal);
	h.edit('Chapter 42 extra');
	await counts.through('edited', signal);
	expect(h.visible()).toEqual({ live: 201, recorded: 200 });
	const first = h.submit('Chapter 42 extra');
	expect(h.visible()).toEqual({ live: 201 });
	h.edit('Chapter 42 extra again');
	await settle();
	expect(h.visible()).toEqual({});
	expect(h.state.status()).toEqual({ sequence: 2, submitted: 1 });
	expect(h.events.at(-1)).toBe('snapshotContent');
	expect(h.reads).toHaveLength(201);
	first();
	await counts.through('firstRecord', signal);
	expect(h.visible()).toEqual({ live: 202, recorded: 201 });
	h.confirm('Chapter 42 extra again');
	await counts.through('recorded', signal);
	expect(h.visible()).toEqual({ live: 202, recorded: 202 });
	h.move('Chapter 42 extra');
	await counts.through('undone', signal);
	expect(h.visible()).toEqual({ live: 201, recorded: 201 });
	h.move('Chapter 42 extra again');
	await counts.through('redone', signal);
	expect(h.visible()).toEqual({ live: 202, recorded: 202 });
	expect(h.reads.slice(200)).toEqual(Array(8).fill(token(42)));
	expect(h.totals).toEqual([200, 200, 201, 202, 201, 202, 201, 201, 202, 202]);

	const renamed = chapters.with(41, { ...chapters[41], title: 'Revised chapter' });
	const moved = renamed.slice();
	[moved[41], moved[42]] = [moved[42], moved[41]];
	const added = moved.toSpliced(43, 0, blank);
	async function verify(
		name: 'renamed' | 'moved' | 'added' | 'undoAdd' | 'redoAdd',
		expected: typeof chapters,
	) {
		await counts.through(name, signal);
		expect(h.modes.slice(-2)).toEqual(['live', 'recorded']);
		expect(h.outlines.slice(-2)).toEqual([expected, expected]);
		expect(h.visible()).toEqual({ live: 202, recorded: 202 });
	}
	h.recordOutline(renamed);
	await verify('renamed', renamed);
	h.recordOutline(moved);
	await verify('moved', moved);
	const paragraph = schema.node('paragraph');
	const doc = schema.node('doc', null, paragraph);
	h.recordOutline(added, new Map([[blank.id, doc]]));
	await verify('added', added);
	h.move(undefined, moved);
	await verify('undoAdd', moved);
	h.move(undefined, added);
	await verify('redoAdd', added);
	expect(h.totals).toHaveLength(20);
	expect(h.reads).toHaveLength(212);
	expect(h.reads.slice(208)).toEqual(Array(4).fill(blank.id));
});

it('refuses a delayed live total across a second edit while the first reply is pending', async () => {
	const h = await setup(true);
	await settle();
	const held = Promise.withResolvers<void>();
	h.holds.set('complete', held.promise);
	h.edit('Chapter 42 extra');
	await settle();
	const obsolete = h.delivery();
	const first = h.submit('Chapter 42 extra');
	h.edit('Chapter 42 extra again');
	held.resolve();
	await settle();
	expect(h.events.filter((op) => op === 'stale')).toHaveLength(1);
	expect(h.visible()).toEqual({});
	first();
	await settle();
	expect(h.visible()).toEqual({ live: 202, recorded: 201 });
	await expect(h.receive(obsolete)).rejects.toThrow();
	expect(h.visible()).toEqual({ live: 202, recorded: 201 });
});

it('rejects out-of-order, incorrect and over-budget acknowledgements', () => {
	const counts = countCheckpoints();
	expect(() => counts.acknowledge('recorded', 200, 100)).toThrow();
	expect(() => counts.acknowledge('live', 201, 100)).toThrow();
	counts.acknowledge('live', 200, 100);
	counts.acknowledge('recorded', 200, 100);
	expect(() => counts.acknowledge('live', 201, 2)).toThrow();
});

it('binds the setup ID, counts 100 chapters per mode and reuses confirmed live bodies', async () => {
	const h = await setup(true);
	await settle();
	expect(h.events.slice(0, 5)).toEqual([
		'bind',
		'scheduled',
		'begin',
		'snapshotContent',
		'claimContent',
	]);
	expect(h.events.slice(-3)).toEqual(['disposeContent', 'complete', 'shown']);
	expect(h.visible()).toEqual({ live: 200, recorded: 200 });
	expect(h.reads).toHaveLength(200);
	h.edit('Chapter 42 edited');
	expect(h.visible()).toEqual({ recorded: 200 });
	await settle();
	expect(h.visible()).toEqual({ live: 201, recorded: 200 });
	h.state.transition('recording');
	expect(h.visible()).toEqual({ live: 201 });
	h.confirm('Chapter 42 edited');
	await settle();
	await h.schedule('live');
	await settle();
	expect(h.visible()).toEqual({ live: 201, recorded: 201 });
	expect(h.reads.slice(200)).toEqual([token(42), token(42)]);
	expect(h.dirty).toEqual([['live'], ['recorded']]);
	h.state.transition('closing');
	expect(h.visible()).toEqual({});
});

it('rejects a result after typing and coalesces hints while awaiting the stale receipt', async () => {
	const h = await setup();
	const held = Promise.withResolvers<void>();
	h.holds.set('complete', held.promise);
	await h.schedule('live');
	await settle();
	h.edit('new words here');
	for (let i = 0; i < 8; i++) {
		await h.schedule('live', 'recorded');
	}
	expect(h.modes).toEqual(['live']);
	const old = h.delivery();
	held.resolve();
	await settle();
	expect(h.modes).toEqual(['live', 'recorded', 'live']);
	expect(h.events.filter((op) => op === 'stale')).toHaveLength(1);
	expect(h.visible()).toEqual({ live: 201, recorded: 200 });
	await expect(h.receive(old)).rejects.toThrow();
	await expect(h.receive(h.delivery())).rejects.toThrow();
});

it('counts the active sibling on each visit without rereading unchanged chapters', async () => {
	const h = await setup(true);
	await settle();
	const seed = { commit: outline.commit, text: 'Chapter 42', total: 200 };
	const a = { commit: 'b'.repeat(40), text: 'Chapter 42 extra', total: 201 };
	const b = { commit: 'c'.repeat(40), text: 'Chapter 42 extra again', total: 202 };
	for (const revision of [b, a, b, seed, a]) {
		const reads = h.reads.length;
		const passes = h.modes.length;
		h.move(revision.text, chapters, revision.commit);
		expect(h.visible()).toEqual({});
		await settle();
		expect(h.modes.slice(passes)).toEqual(['live', 'recorded']);
		expect(h.reads.slice(reads)).toEqual([token(42), token(42)]);
		expect(h.visible()).toEqual({ live: revision.total, recorded: revision.total });
	}
	h.edit('Chapter 42 extra again');
	await settle();
	expect(h.visible()).toEqual({ live: 202, recorded: 201 });
	expect(h.reads).toHaveLength(211);
});

it('uses positions, not matching commits, and ignores foreign attempts without consuming the pin', async () => {
	const h = await setup();
	const held = Promise.withResolvers<void>();
	h.holds.set('complete', held.promise);
	await h.schedule('recorded');
	await settle();
	await expect(h.receive({ ...h.delivery(), attemptId: token(999) })).rejects.toThrow();
	h.move();
	h.move();
	held.resolve();
	await settle();
	expect(h.events.at(-1)).toBe('stale');
	expect(h.visible()).toEqual({});
});

it('coalesces dirty signals behind one acknowledgement and isolates a stalled display from writing', async () => {
	const h = await setup();
	const held = Promise.withResolvers<void>();
	h.holds.set(
		'dirty',
		held.promise.then(() => ack),
	);
	h.edit('one');
	await settle();
	h.edit('two');
	h.confirm('one');
	h.edit('three');
	await settle();
	expect(h.dirty).toEqual([['live']]);
	h.holds.set('dirty', stalled());
	held.resolve();
	await settle();
	expect(h.dirty).toEqual([['live'], ['live', 'recorded']]);
	await vi.advanceTimersByTimeAsync(2000);
	expect(h.display.signal.aborted).toBe(true);
	h.edit('four');
	expect(h.state.status().sequence).toBe(4);
	expect(h.state.signal.aborted).toBe(false);
});

it('shares one setup deadline across begin and claim', async () => {
	const h = await setup();
	const held = Promise.withResolvers<void>();
	h.holds.set('begin', held.promise);
	h.holds.set('claimContent', stalled());
	await h.schedule('live');
	await vi.advanceTimersByTimeAsync(9500);
	held.resolve();
	await vi.advanceTimersByTimeAsync(500);
	expect(h.events).toContain('abandon');
	expect(h.events).toContain('disposeContent');
	expect(h.totals).toEqual([]);
});

it('abandons an unconfirmed disposal without publishing a partial result', async () => {
	const h = await setup();
	h.holds.set('disposeContent', Promise.resolve({ v: 1, result: 'not acknowledged' }));
	await h.schedule('live');
	await settle();
	expect(h.events.at(-1)).toBe('abandon');
	expect(h.totals).toEqual([]);
});

it.each(['live', 'recorded'] as const)(
	'abandons a %s pass if the last chapter fails',
	async (mode) => {
		const h = await setup();
		const last = Promise.withResolvers<void>();
		h.holds.set(token(100), last.promise);
		await h.schedule(mode);
		await settle();
		expect(h.reads).toEqual(chapters.map(({ id }) => id));
		last.reject(new Error('Chapter unavailable'));
		await settle();
		expect(h.consumer.signal.aborted).toBe(true);
		expect(h.events.slice(-3)).toEqual(['cancel', 'disposeContent', 'abandon']);
		expect(h.totals).toEqual([]);
		expect(h.visible()).toEqual({});
		await expect(h.schedule(mode)).rejects.toThrow();
		h.edit('Still writable');
		h.confirm('Still writable');
		expect(h.state.status()).toEqual({ sequence: 1, submitted: 1 });
		expect(h.state.signal.aborted).toBe(false);
	},
);

it('rejects a live count edited during its final read and refreshes only the changed body', async () => {
	const h = await setup();
	const last = Promise.withResolvers<void>();
	h.holds.set(token(100), last.promise);
	await h.schedule('live');
	await settle();
	expect(h.reads).toHaveLength(100);
	h.edit('Chapter 42 extra');
	await h.schedule('live');
	last.resolve();
	await settle();
	expect(h.totals).toEqual([200, 201]);
	const receipts = h.events.filter((event) => event === 'shown' || event === 'stale');
	expect(receipts).toEqual(['stale', 'shown']);
	expect(h.reads.slice(100)).toEqual([token(42)]);
	expect(h.visible()).toEqual({ live: 201 });
});

it('closes during a read and rejects the previous opening’s delivery during a cold restart', async () => {
	const old = await setup(true);
	await settle();
	const delivery = old.delivery();
	const read = Promise.withResolvers<void>();
	old.holds.set(token(42), read.promise);
	old.edit('Chapter 42 extra');
	await settle();
	expect(old.reads).toHaveLength(201);
	old.state.transition('closing');
	expect(old.visible()).toEqual({});
	// Native Close retires the activation independently of the editor's local teardown.
	old.state.stop();
	old.consumer.stop();
	read.resolve();
	await settle();
	expect(old.events.slice(-3)).toEqual(['cancel', 'disposeContent', 'abandon']);
	expect(old.totals).toEqual([200, 200]);
	await expect(old.receive(delivery)).rejects.toThrow();
	await expect(old.schedule('live')).rejects.toThrow();

	const reopened = await setup();
	const held = Promise.withResolvers<void>();
	reopened.holds.set('complete', held.promise);
	await reopened.schedule('recorded');
	await settle();
	expect(reopened.delivery().freshness).toBe(delivery.freshness);
	await expect(reopened.receive(delivery)).rejects.toThrow();
	expect(reopened.visible()).toEqual({});
	held.resolve();
	await settle();
	await reopened.schedule('live');
	await settle();
	const ids = chapters.map(({ id }) => id);
	expect(reopened.reads).toEqual([...ids, ...ids]);
	expect(reopened.visible()).toEqual({ live: 200, recorded: 200 });
});

it('cancels an active read, disposes, and drops pending work on revocation', async () => {
	const h = await setup();
	h.holds.set('readContent', stalled());
	await h.schedule('live', 'recorded');
	await settle();
	h.consumer.stop();
	h.display.stop();
	await settle();
	expect(h.events.slice(-3)).toEqual(['cancel', 'disposeContent', 'abandon']);
	expect(h.modes).toEqual(['live']);
	expect(h.totals).toEqual([]);
	await expect(h.schedule('recorded')).rejects.toThrow();
	h.edit('Chapter 42 extra');
	h.confirm('Chapter 42 extra');
	expect(h.state.status()).toEqual({ sequence: 1, submitted: 1 });
	expect(h.state.signal.aborted).toBe(false);
	expect(h.visible()).toEqual({});
});

it('preserves live results across a no-op record but rejects the previous recorded position', async () => {
	const h = await setup();
	await h.schedule('live');
	await settle();
	const held = Promise.withResolvers<void>();
	h.holds.set('complete', held.promise);
	await h.schedule('recorded');
	await settle();
	h.confirm('Chapter 42');
	held.resolve();
	await settle();
	expect(h.visible()).toEqual({ live: 200 });
	expect(h.events.at(-1)).toBe('stale');
	expect(h.dirty).toEqual([['recorded']]);
});

it('expires the local pin even when the host never sends a result', async () => {
	const h = await setup();
	h.holds.set('complete', stalled());
	await h.schedule('live');
	await settle();
	const late = h.delivery();
	await vi.advanceTimersByTimeAsync(60_000);
	await expect(h.receive(late)).rejects.toThrow();
	expect(h.visible()).toEqual({});
	expect(h.consumer.signal.aborted).toBe(true);
	expect(h.events.at(-1)).toBe('abandon');
});

it('rejects reversed and duplicate hint modes without starting work', async () => {
	const h = await setup();
	await expect(h.schedule('recorded', 'live')).rejects.toThrow();
	await expect(h.schedule('live', 'live')).rejects.toThrow();
	expect(h.events).toEqual(['bind']);
});

it('does not replay a displayed total after a lost receipt', async () => {
	const h = await setup();
	h.holds.set('received', stalled());
	await h.schedule('live', 'recorded');
	await settle();
	expect(h.visible()).toEqual({ live: 200 });
	await vi.advanceTimersByTimeAsync(2000);
	expect(h.visible()).toEqual({});
	expect(h.consumer.signal.aborted).toBe(true);
	expect(h.display.signal.aborted).toBe(true);
	expect(h.totals).toEqual([200]);
});
