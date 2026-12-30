import { Channel, invoke } from '@tauri-apps/api/core';

import { attachNative, type NativePort } from '../../../src/lib/plugins/native/adapter';
import { rejection } from '../../../src/lib/plugins/native/replies';
import { bounded, check, readOutcome, run, step, waitForStatus } from './fixture';
import { expectSubscriptionRefusal, indexRound } from './index-round';

const port: NativePort = {
	invoke(route, raw, receiver) {
		if (!receiver) {
			return bounded(invoke(route, { raw }));
		}
		const channel = new Channel<unknown>((notice) => receiver.receive(notice));
		receiver.signal.addEventListener(
			'abort',
			() => {
				channel.onmessage = () => {};
			},
			{ once: true },
		);
		return bounded(invoke(route, { raw, channel }));
	},
	message: (code) => code,
	reportListenerError() {},
};

function enrollment(session: string) {
	const offers = new Channel<unknown>();

	async function receive(command: 'fixture_enroll' | 'fixture_recover') {
		const next = Promise.withResolvers<unknown>();
		offers.onmessage = next.resolve;
		const args = command === 'fixture_enroll' ? { session, offers } : { session };
		const delivery = Promise.all([invoke<void>(command, args), next.promise]);
		const [, offer] = await bounded(delivery);
		return offer;
	}

	return {
		enroll: () => receive('fixture_enroll'),
		recover: () => receive('fixture_recover'),
	};
}

async function expectRefusal(raw: string, expected: 'invalid-input' | 'permission-denied') {
	try {
		await bounded(invoke('plugin_request', { raw }));
	} catch (reason) {
		const code = rejection(reason);
		check(code === expected);
		return;
	}
	throw new Error('Unexpected request success');
}

async function firstRound(session: string) {
	let attachments = 0;
	let confirmations = 0;
	let credential: string | undefined;
	const lossy: NativePort = {
		...port,
		async invoke(route, raw, channel) {
			const reply = await port.invoke(route, raw, channel);
			if (route === 'plugin_activation') {
				const request = JSON.parse(raw);
				if (request.op === 'attach') {
					attachments++;
					if (attachments === 1) {
						throw new Error('Lost attachment reply');
					}
				} else if (request.op === 'confirm') {
					confirmations++;
					if (confirmations === 1) {
						throw new Error('Lost confirmation reply');
					}
					credential = request.credential;
				}
			}
			return reply;
		},
	};

	step('Round 1: enrolling and recovering a lost attachment reply');
	const channel = enrollment(session);
	const offer = await channel.enroll();
	const activation = await attachNative(lossy, offer, channel.recover);
	check(attachments === 2);
	step('Retrying lost confirmation');
	await activation.confirm();
	check(confirmations === 2 && typeof credential === 'string');
	const { projectFiles, externalLinks } = activation.services;
	check(projectFiles !== null && externalLinks === null);

	step('Checking binary read and missing file');
	const bytes = await projectFiles.read('fixture.bin');
	const expected = [87, 73, 68, 69, 0, 255, 128, 10];
	check(bytes.length === expected.length && expected.every((byte, i) => bytes[i] === byte));
	const missing = await readOutcome(projectFiles, 'missing.bin');
	check(missing === 'not-found');

	step('Checking subscription denial with read access only');
	await expectSubscriptionRefusal(projectFiles, 'permission-denied');
	step('Checking malformed request rejection');
	await expectRefusal('{', 'invalid-input');
	step('Checking refusal of an undeclared link open');
	const raw = JSON.stringify({
		v: 1,
		op: 'open',
		credential,
		requestId: '4',
		url: 'https://example.invalid/',
	});
	await expectRefusal(raw, 'permission-denied');
}

async function thirdRound(session: string) {
	step('Round 3: checking subscription cleanup after reload');
	await waitForStatus(session, (state) => state.subscriptions === 0);
	step('Attaching without confirmation');
	const offer = await enrollment(session).enroll();
	const activation = await attachNative(port, offer);
	const files = activation.services.projectFiles;
	check(files !== null);

	const waitForReads = (pending: number, cancelled: number) =>
		waitForStatus(session, (state) => state.pending === pending && state.cancelled === cancelled);
	step('Waiting for two admitted reads');
	const controller = new AbortController();
	const first = readOutcome(files, 'fixture.bin', controller.signal);
	const second = readOutcome(files, 'fixture.bin');
	await waitForReads(2, 0);
	step('Checking rejection at capacity');
	const third = await readOutcome(files, 'fixture.bin');
	check(third === 'limit-exceeded');

	step('Cancelling the first read and checking native settlement');
	controller.abort();
	const cancelled = await first;
	check(cancelled === 'cancelled');
	await waitForReads(1, 1);

	step('Refilling capacity and ending the activation');
	const fourth = readOutcome(files, 'fixture.bin');
	await waitForReads(2, 1);
	await activation.end();
	const remaining = await Promise.all([second, fourth]);
	check(remaining.every((code) => code === 'revoked'));
	step('Waiting for native cleanup');
	await waitForReads(0, 1);
}

void run(async ({ session, round }) => {
	if (round === 1) {
		await firstRound(session);
		return 'reload';
	}
	if (round === 2) {
		step('Round 2: enrolling with list access only');
		const offer = await enrollment(session).enroll();
		await indexRound(session, port, offer);
		return 'reload';
	}
	check(round === 3);
	await thirdRound(session);
	return 'passed';
});
