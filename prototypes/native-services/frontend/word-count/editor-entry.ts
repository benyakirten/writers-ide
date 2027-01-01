import { invoke } from '@tauri-apps/api/core';
import { denyPlugin, run } from '../capture/fixture';
import { fields, id } from '../capture/wire';
import { step } from '../fixture';
import { denyCounter, transport } from './transport';
import { incrementalWorkspace } from './workspace';

void run(async (session, context) => {
	fields(context, 'session');
	id(session);
	await denyPlugin();
	await denyCounter(session);
	step('Opening chapter 42 for live and recorded counts through Undo and Redo');
	await incrementalWorkspace(
		document.querySelector('main')!,
		document.querySelector('output')!,
		session,
		{
			writer: (raw) => invoke('fixture_writer', { raw }),
			upload: (body) => invoke('editor_capture', typeof body === 'string' ? { raw: body } : body),
			enroll: (fail) => transport('editor_capture', fail),
			display: (fail) => transport('fixture_display', fail),
		},
	);
	step(
		'Twenty totals acknowledged across edits, outline changes and history moves. One chapter load. Project closed.',
	);
	return 'passed';
});
