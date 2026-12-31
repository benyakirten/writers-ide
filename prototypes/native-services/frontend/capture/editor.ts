import { Channel, invoke } from '@tauri-apps/api/core';
import { ack } from '../../../../src/lib/plugins/native/replies';
import { bounded, step } from '../fixture';
import { denyPlugin, diagnostic, run } from './fixture';
import { editor } from './upload';
import { fields, id, raw } from './wire';

void run(async (session, context) => {
	const data = fields(context, 'session', 'positionId');
	await denyPlugin();
	step('Enrolling editor');
	const capture = editor(session, id(data.positionId), (body) =>
		invoke('editor_capture', typeof body === 'string' ? { raw: body } : body),
	);
	async function receive(notice: unknown) {
		try {
			const result = await capture(notice);
			step(
				`${result.scenario}: ${result.elapsed.toFixed(1)} ms, ${result.frameCount} frames, ${result.bytes} upload bytes, peak frame ${result.peakFrame} bytes, slowest ack ${result.slowestAck.toFixed(1)} ms`,
			);
		} catch (error) {
			step(`Capture stopped: ${diagnostic(error)}`);
		}
	}
	const channel = new Channel<unknown>((notice) => void receive(notice));
	const request = { raw: raw({ op: 'enroll', session }), channel };
	ack(await bounded(invoke('editor_capture', request)));
	return 'passed';
});
