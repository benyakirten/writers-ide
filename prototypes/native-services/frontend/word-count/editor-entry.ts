import { invoke } from '@tauri-apps/api/core';
import { denyPlugin } from '../capture/fixture';
import { runRole } from './run';
import { measuredWorkspace } from './trial-workspace';
import { step } from '../fixture';
import { denyCounter, transport } from './transport';
import { incrementalWorkspace, type WorkspacePort } from './workspace';

void runRole('editor', async ({ session }, trial, startProgress, workload) => {
	const progress = startProgress();
	progress?.begin('bind');
	await denyPlugin();
	await denyCounter(session);
	step('Opening chapter 42 for live and recorded counts through Undo and Redo');
	const target = document.querySelector('main')!;
	const output = document.querySelector('output')!;
	const port: WorkspacePort = {
		writer: (raw) => invoke('fixture_writer', { raw }),
		upload: (body) => invoke('editor_capture', typeof body === 'string' ? { raw: body } : body),
		enroll: (fail) => transport('editor_capture', fail),
		display: (fail) => transport('fixture_display', fail),
	};
	if (trial) {
		return measuredWorkspace(target, output, session, port, trial, progress, workload);
	}
	await incrementalWorkspace(target, output, session, port);
	step(
		'Twenty totals acknowledged across edits, outline changes and history moves. One chapter load. Project closed.',
	);
	return {};
});
