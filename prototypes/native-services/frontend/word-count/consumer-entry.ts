import { invoke } from '@tauri-apps/api/core';
import { confirmOffer, denySnapshot } from '../capture/activation';
import { runRole } from './run';
import { consumerTrial } from './trial-consumer';
import { check, Failure } from '../capture/wire';
import { scenario } from './trial';
import { step } from '../fixture';
import { createConsumer } from './consumer';
import { controls } from './control';
import { countCheckpoints } from './checkpoints';
import { denyWorkspace, transport } from './transport';

async function denyBinding(session: string, credential: string) {
	const send = transport('fixture_counter', (error) => lane.stop(error));
	const lane = controls(session, send, credential);
	try {
		await lane.confirm('bind', {}, Infinity, async () => lane.stop());
	} catch (error) {
		check(error instanceof Failure && error.message === 'permission-denied');
		return;
	}
	throw new Error('Unexpected counter access');
}

void runRole('consumer', async ({ session, round, offer }, trial, startProgress, workload) => {
	await denyWorkspace(session);
	step(`Round ${round}: attaching and confirming`);
	const { activation, credential } = await confirmOffer(offer);
	if (round === 1) {
		try {
			step('Checking file-only snapshot and counter refusal');
			await denySnapshot(credential);
			await denyBinding(session, credential);
		} finally {
			await activation.end();
		}
		return 'reload';
	}

	if (trial) {
		const measurement = consumerTrial(trial, startProgress(), workload);
		const consumer = createConsumer(
			session,
			credential,
			transport('fixture_counter', (error) => consumer.stop(error)),
			(route, raw) => invoke(route, { raw }),
			() => {},
			undefined,
			undefined,
			measurement,
		);
		window.addEventListener('pagehide', () => consumer.stop(), { once: true });
		await consumer.bind();
		return scenario(performance.now() + 75_000, measurement.result, consumer.signal);
	}
	step('Binding for overlapping edits, outline changes and history checks');
	const counts = countCheckpoints();
	let reads = 0;
	const consumer = createConsumer(
		session,
		credential,
		transport('fixture_counter', (error) => consumer.stop(error)),
		(route, raw) => invoke(route, { raw }),
		({ operation }) => {
			if (operation === 'read') {
				reads++;
			}
		},
		undefined,
		(mode, total) => {
			counts.acknowledge(mode, total, reads);
			step(`${mode}: ${total} words, ${reads} reads, completion confirmed`);
			reads = 0;
		},
	);
	window.addEventListener('pagehide', () => consumer.stop(), { once: true });
	await consumer.bind();
	await counts.through('redoAdd', consumer.signal);
	// Native Close owns revocation of the confirmed second activation.
	return {};
});
