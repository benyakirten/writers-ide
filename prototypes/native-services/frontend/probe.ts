import { Channel, invoke } from '@tauri-apps/api/core';
import { bounded, check, run, step } from './fixture';

async function denied(command: string, args: Record<string, unknown>) {
	step(`Checking access denial for ${command}`);
	try {
		await bounded(invoke(command, args));
	} catch (reason) {
		// Release builds omit the window and capability details sent by debug builds.
		check(typeof reason === 'string');
		check(
			reason === `Command ${command} not allowed by ACL` ||
				reason.startsWith(`${command} not allowed on window `) ||
				reason.startsWith(`${command} explicitly denied on origin `),
		);
		return;
	}
	throw new Error('Unexpected command access');
}

void run(async ({ session, round }) => {
	check(round === 1);
	await denied('fixture_enroll', { session, offers: new Channel<unknown>() });
	await denied('fixture_recover', { session });
	await denied('fixture_status', { session });
	await denied('fixture_advance', { session });

	const identity = { v: 1, credential: 'dummy', requestId: '1' };
	await denied('plugin_activation', {
		raw: JSON.stringify({ v: 1, op: 'attach', attemptId: 'dummy', ticket: 'dummy' }),
	});
	await denied('plugin_request', {
		raw: JSON.stringify({ ...identity, op: 'read', path: 'fixture.bin' }),
	});
	await denied('plugin_control', { raw: JSON.stringify({ ...identity, op: 'cancel' }) });
	return 'passed';
});
