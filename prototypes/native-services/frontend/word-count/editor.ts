import { ack } from '../../../../src/lib/plugins/native/replies';
import { frames, receipt, type Send } from '../capture/upload';
import { active, check, cleanup, encoder, fields, id, raw, wait } from '../capture/wire';
import type { createWriter } from './writer';
import type { Display } from './display';

type Opening = ReturnType<typeof createWriter>['opening'];

export function captureEditor(session: string, opening: Opening, send: Send, display?: Display) {
	let busy = false;
	return async function capture(value: unknown) {
		const deadline = performance.now() + 10_000;
		const notice = fields(value, 'v', 'attemptId', 'freshness');
		const attemptId = id(notice.attemptId);
		const mode = notice.freshness;
		check(notice.v === 1 && (mode === 'live' || mode === 'recorded') && !busy);
		const { state, signal } = opening();
		const control = (op: string, extra?: object) => send(raw({ op, session, attemptId, ...extra }));
		let bytes = 0;
		async function upload(stream: number, data: unknown) {
			active(deadline, signal);
			const part = encoder.encode(JSON.stringify(data));
			for (const { frame, nextOffset } of frames(attemptId, stream, {
				total: part.length,
				parts: [part],
			})) {
				const until = Math.min(deadline, performance.now() + 2000);
				const reply = await wait(until, () => send(frame), signal);
				receipt(reply, attemptId, stream, nextOffset);
				bytes += frame.length;
			}
		}
		busy = true;
		try {
			// Resolve the token inside the ordered turn. A queued recording may have changed it.
			const frozen = await state.request(mode, async (_, sequence, interrupt) => {
				const { positionId } = opening();
				display?.pin(attemptId, mode, sequence ?? positionId);
				const pin = { positionId, sequence: sequence?.toString() };
				ack(await wait(deadline, () => control('pin', pin), interrupt));
			});
			if (frozen.bodies) {
				const edits = Array.from(frozen.bodies.keys());
				await upload(0, { edits, outline: frozen.outline });
				let stream = 0;
				for (const doc of frozen.bodies.values()) {
					stream++;
					await upload(stream, doc.toJSON());
				}
			}
			opening();
			ack(await wait(deadline, () => control('finish'), signal));
			return { bytes, sequence: frozen.sequence };
		} catch (error) {
			display?.discard(attemptId);
			cleanup(() => control('abort'));
			throw error;
		} finally {
			busy = false;
		}
	};
}
