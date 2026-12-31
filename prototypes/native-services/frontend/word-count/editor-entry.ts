import { invoke } from '@tauri-apps/api/core';
import { denyPlugin, run } from '../capture/fixture';
import { fields, id } from '../capture/wire';
import { step } from '../fixture';
import { denyCounter, transport } from './transport';
import { initialWorkspace } from './workspace';

void run(async (session, context) => {
	fields(context, 'session');
	id(session);
	await denyPlugin();
	await denyCounter(session);
	step('Opening chapter 42 and waiting for both word counts');
	await initialWorkspace(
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
	step('Both 200-word totals acknowledged. One chapter mounted and loaded. Project closed.');
	return 'passed';
});
