import { ack } from '../../../../src/lib/plugins/native/replies';
import { chapter, count, draft, scenarios, type Scenario } from './scenarios';
import {
	active,
	chapterLimit,
	check,
	cleanup,
	encoder,
	fields,
	id,
	outlineLimit,
	raw,
	wait,
} from './wire';

const payload = 65536 - 32;
type Stream = { total: number; parts: Iterable<Uint8Array> };
export interface Send {
	(body: string | Uint8Array): Promise<unknown>;
}

function plan(scenario: Scenario) {
	const outline = Array.from({ length: count(scenario) }, (_, index) => chapter(index + 1));
	const pending = outline.filter((_, index) => index === 0 || index >= 3);
	const edits = pending.map((entry) => entry.id);
	const json = JSON.stringify({ edits, outline: scenario === 'many' ? outline : undefined });
	const bytes = encoder.encode(json);
	return { stream: { total: bytes.length, parts: [bytes] }, pending };
}

function body(scenario: Scenario, number: number): Stream {
	const { first, unit, copies } = draft(scenario, number);
	// Escape each scalar-aligned piece once. Only the current frame needs a contiguous buffer.
	const prefix = encoder.encode(
		'{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":' +
			JSON.stringify(first).slice(0, -1),
	);
	const repeat = encoder.encode(JSON.stringify(unit).slice(1, -1));
	const suffix = encoder.encode('"}]}]}');
	function* parts() {
		yield prefix;
		for (let index = 0; index < copies; index++) {
			yield repeat;
		}
		yield suffix;
	}
	return { total: prefix.length + copies * repeat.length + suffix.length, parts: parts() };
}

export function* frames(attemptId: string, stream: number, { total, parts }: Stream) {
	id(attemptId);
	check(Number.isInteger(stream) && stream >= 0 && stream <= 10000);
	check(
		Number.isInteger(total) && total > 0 && total <= (stream === 0 ? outlineLimit : chapterLimit),
	);
	const header = new Uint8Array(32);
	const view = new DataView(header.buffer);
	header[0] = 1;
	header[1] = stream === 0 ? 1 : 2;
	for (let i = 0; i < 16; i++) {
		header[2 + i] = Number.parseInt(attemptId.slice(i * 2, i * 2 + 2), 16);
	}
	view.setUint16(18, stream);
	view.setUint32(24, total);
	let offset = 0;
	let frame = new Uint8Array(32 + Math.min(total, payload));
	let used = 0;
	for (const part of parts) {
		check(offset + used + part.length <= total);
		let cursor = 0;
		while (cursor < part.length) {
			const size = Math.min(part.length - cursor, frame.length - 32 - used);
			frame.set(part.subarray(cursor, cursor + size), 32 + used);
			used += size;
			cursor += size;
			if (used === frame.length - 32) {
				view.setUint32(20, offset);
				view.setUint32(28, used);
				frame.set(header);
				offset += used;
				yield { frame, nextOffset: offset };
				used = 0;
				frame = new Uint8Array(32 + Math.min(total - offset, payload));
			}
		}
	}
	check(offset === total);
}

export function receipt(value: unknown, attemptId: string, stream: number, offset: number) {
	const reply = fields(value, 'v', 'result');
	check(reply.v === 1);
	const data = fields(reply.result, 'attemptId', 'stream', 'nextOffset');
	check(data.attemptId === attemptId && data.stream === stream && data.nextOffset === offset);
}

export function editor(session: string, positionId: string, send: Send) {
	id(positionId);
	let sequence = 0;
	return async function capture(value: unknown) {
		const started = performance.now();
		const deadline = started + 10_000;
		const notice = fields(value, 'v', 'attemptId', 'freshness');
		const attemptId = id(notice.attemptId);
		const control = (op: string, extra?: object) => send(raw({ op, session, attemptId, ...extra }));
		let bytes = 0;
		let frameCount = 0;
		let peakFrame = 0;
		let slowestAck = 0;
		async function upload(stream: number, source: Stream) {
			for (const { frame, nextOffset } of frames(attemptId, stream, source)) {
				const sent = performance.now();
				const reply = await wait(Math.min(deadline, sent + 2000), () => send(frame));
				receipt(reply, attemptId, stream, nextOffset);
				slowestAck = Math.max(slowestAck, performance.now() - sent);
				bytes += frame.length;
				peakFrame = Math.max(peakFrame, frame.length);
				frameCount++;
				active(deadline);
			}
		}
		try {
			check(notice.v === 1 && (notice.freshness === 'live' || notice.freshness === 'recorded'));
			// Rust admits one turn. Freeze the generated edit before pin, not after its reply.
			const scenario =
				notice.freshness === 'live' ? scenarios[sequence % scenarios.length] : undefined;
			if (scenario) {
				sequence++;
			}
			const pin = { positionId, sequence: scenario ? String(sequence) : undefined };
			ack(await wait(deadline, () => control('pin', pin)));
			if (scenario) {
				const { stream, pending } = plan(scenario);
				await upload(0, stream);
				for (const [index, entry] of pending.entries()) {
					active(deadline);
					await upload(index + 1, body(scenario, Number.parseInt(entry.id, 16)));
				}
			}
			ack(await wait(deadline, () => control('finish')));
			return {
				scenario: scenario ?? 'recorded',
				bytes,
				frameCount,
				peakFrame,
				slowestAck,
				elapsed: performance.now() - started,
			};
		} catch (error) {
			cleanup(() => control('abort'));
			throw error;
		}
	};
}
