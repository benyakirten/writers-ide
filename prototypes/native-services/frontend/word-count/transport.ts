import { Channel, invoke } from '@tauri-apps/api/core';
import { denied, denyEditor } from '../capture/fixture';
import type { Control } from './control';

export function transport(
	command: 'fixture_counter' | 'fixture_display' | 'editor_capture',
	failed: (error: unknown) => void,
): Control {
	return (raw, receive) => {
		if (!receive) {
			return invoke(command, { raw });
		}
		const channel = new Channel<unknown>((notice) => {
			void receive(notice).catch(failed);
		});
		return invoke(command, { raw, channel });
	};
}

export function denyCounter(session: string) {
	return denied(
		'fixture_counter',
		{ op: 'bind', session, credential: '0'.repeat(32) },
		new Channel(),
	);
}

export async function denyWorkspace(session: string) {
	await denyEditor(session);
	await denied('fixture_writer', { op: 'open', session, operationId: '1' });
	await denied('fixture_display', { op: 'bind', session }, new Channel());
}
