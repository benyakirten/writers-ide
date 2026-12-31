import { Schema } from 'prosemirror-model';
import { afterEach, expect, it, vi } from 'vitest';
import { createCaptureState } from '../../../../src/lib/editor/local-project/capture-state';
import { workspaceOperations } from '../../../../src/lib/editor/local-project/workspace-operations';
import type { Send } from '../capture/upload';
import { captureEditor } from './editor';
import { createWriter } from './writer';

const schema = new Schema({
	nodes: { doc: { content: 'paragraph+' }, paragraph: { content: 'text*' }, text: {} },
});
const session = '1'.repeat(32);
const positionId = '2'.repeat(32);
const attemptId = '3'.repeat(32);
const chapter = { id: '4'.repeat(32), title: 'Chapter 42' };
const commit = 'a'.repeat(40);
const outline = { title: 'Manuscript', chapters: [chapter], commit, publishedCommit: commit };
const notice = { v: 1, attemptId, freshness: 'live' };
const ack = { v: 1, result: null };

function edits(text: string) {
	const paragraph = schema.node('paragraph', null, schema.text(text));
	return new Map([[chapter.id, schema.node('doc', null, paragraph)]]);
}

async function setup(upload: Send) {
	const calls: string[] = [];
	const project = createWriter(session, async (raw) => {
		const { op } = JSON.parse(raw);
		calls.push(op);
		if (op === 'open') {
			return { v: 1, result: { positionId, outline, initialChapterId: chapter.id } };
		}
		if (op === 'close') {
			return ack;
		}
		throw new Error('Unexpected operation');
	});
	const writer = workspaceOperations(project.writer);
	await writer.openProject();
	let tail = Promise.resolve();
	function order<T>(run: () => Promise<T>) {
		const result = tail.then(run);
		tail = result.then(
			() => {},
			() => {},
		);
		return result;
	}
	const state = createCaptureState(outline, order);
	project.writer.observe(state);
	const capture = captureEditor(session, project.opening, upload);
	return { calls, writer, capture, state, order };
}

afterEach(() => vi.useRealTimers());

it('interrupts an outstanding pin and refuses a competing turn', async () => {
	const started = Promise.withResolvers<void>();
	const controls: string[] = [];
	const { state, capture, order } = await setup(async (raw) => {
		const { op } = JSON.parse(String(raw));
		controls.push(op);
		if (op === 'pin') {
			started.resolve();
			return new Promise(() => {});
		}
		return ack;
	});
	const pending = capture(notice);
	await started.promise;
	await expect(capture(notice)).rejects.toThrow();
	state.submit(edits('new'), []);
	await expect(pending).rejects.toThrow();
	await order(async () => controls.push('writer'));
	expect(controls).toEqual(['pin', 'abort', 'writer']);
});

it('releases project order before upload and keeps the frozen body across newer edits', async () => {
	const started = Promise.withResolvers<void>();
	const resume = Promise.withResolvers<void>();
	const streams: unknown[] = [];
	const { state, capture, order } = await setup(async (data) => {
		if (typeof data === 'string') {
			return ack;
		}
		const stream = new DataView(data.buffer).getUint16(18);
		streams.push(JSON.parse(new TextDecoder().decode(data.subarray(32))));
		if (stream === 0) {
			started.resolve();
			await resume.promise;
		}
		return { v: 1, result: { attemptId, stream, nextOffset: data.length - 32 } };
	});
	const first = edits('first');
	state.accept(outline.chapters, first);
	const pending = capture(notice);
	await started.promise;
	const sequence = state.submit(first, []);
	await order(async () => state.confirm(sequence, commit, outline.chapters));
	state.accept(outline.chapters, edits('later'));
	resume.resolve();
	await expect(pending).resolves.toMatchObject({ sequence: 1 });
	expect(streams).toEqual([{ edits: [chapter.id] }, first.get(chapter.id)?.toJSON()]);
});

it('stops a stalled frame at the acknowledgement deadline without blocking Close', async () => {
	vi.useFakeTimers();
	const { writer, capture, calls } = await setup(async (input) =>
		typeof input === 'string' ? ack : new Promise(() => {}),
	);
	const failed = expect(capture(notice)).rejects.toThrow('deadline-exceeded');
	await vi.advanceTimersByTimeAsync(2000);
	await failed;
	await writer.closeProject();
	await expect(capture(notice)).rejects.toThrow();
	expect(calls).toEqual(['open', 'close']);
});

it('never invokes desktop operations or file settings for the isolated workspace', async () => {
	const { writer, calls } = await setup(async () => ack);
	expect(await writer.readFileUpdateInterval()).toBeNull();
	expect(() => writer.createProject('unexpected')).toThrow('Unsupported');
	expect(() => writer.readProjectHistory()).toThrow('Unsupported');
	expect(() => writer.setFileUpdateInterval(5)).toThrow('Unsupported');
	expect(() => writer.finishExit()).toThrow('Unsupported');
	expect(calls).toEqual(['open']);
});
