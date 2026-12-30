import { invoke } from '@tauri-apps/api/core';
import {
	isNativeServiceError,
	type FileIndexStatus,
	type ProjectFiles,
} from '@writers-ide/plugins/native';
import { attachNative, type NativePort } from '../../../src/lib/plugins/native/adapter';
import { bounded, check, readOutcome, step, waitForStatus } from './fixture';

export async function expectSubscriptionRefusal(
	files: ProjectFiles,
	expected: 'permission-denied' | 'limit-exceeded',
) {
	let delivered = false;
	try {
		await bounded(
			files.subscribeIndex(() => {
				delivered = true;
			}),
		);
	} catch (reason) {
		check(!delivered && isNativeServiceError(reason) && reason.code === expected);
		return;
	}
	throw new Error('Unexpected subscription success');
}

function holdSecondAck(port: NativePort) {
	const held = Promise.withResolvers<void>();
	const release = Promise.withResolvers<void>();
	let firstId: string | undefined;
	let acknowledgements = 0;
	let failures = 0;

	const gated: NativePort = {
		...port,
		async invoke(route, raw, channel) {
			const request = JSON.parse(raw);
			if (request.op === 'subscribeIndex') {
				firstId ??= request.requestId;
			}
			if (request.op === 'ackIndex' && request.requestId === firstId) {
				acknowledgements++;
				if (acknowledgements === 2) {
					held.resolve();
					await bounded(release.promise);
				}
			}
			return port.invoke(route, raw, channel);
		},
		reportListenerError() {
			failures++;
		},
	};
	return { port: gated, held: held.promise, release: release.resolve, failures: () => failures };
}

async function observe(files: ProjectFiles, revision: string, reconciling: boolean) {
	let count = 0;
	let latest: FileIndexStatus | undefined;
	let changed = Promise.withResolvers<void>();
	function receive(status: FileIndexStatus) {
		count++;
		latest = status;
		changed.resolve();
		changed = Promise.withResolvers<void>();
	}
	function matches(expected: string, busy: boolean) {
		return latest?.revision === expected && latest.reconciling === busy;
	}
	async function waitFor(expected: string, busy: boolean) {
		while (!matches(expected, busy)) {
			await changed.promise;
		}
	}
	const dispose = await bounded(files.subscribeIndex(receive));
	// Setup must deliver the initial status before returning the disposer.
	check(count === 1 && matches(revision, reconciling));
	return { dispose, count: () => count, matches, waitFor };
}

export async function indexRound(session: string, port: NativePort, offer: unknown) {
	const gate = holdSecondAck(port);
	const activation = await attachNative(gate.port, offer);
	await activation.confirm();
	const files = activation.services.projectFiles;
	check(files !== null);
	step('Checking read denial with list access only');
	const read = await readOutcome(files, 'fixture.bin');
	check(read === 'permission-denied');

	step('Checking initial delivery before subscription setup resolves');
	const slow = await observe(files, '0', false);
	const fast = await observe(files, '0', false);
	async function advance(revision: string, reconciling: boolean) {
		await bounded(invoke<void>('fixture_advance', { session }));
		await bounded(fast.waitFor(revision, reconciling));
	}

	step('Holding the first subscriber’s update acknowledgement');
	await advance('1', false);
	await bounded(gate.held);
	check(slow.count() === 2 && slow.matches('1', false));
	step('Checking independent progress through the index burst');
	await advance('10001', false);
	step('Checking readiness change without a revision change');
	await advance('10001', true);
	const state = await waitForStatus(session, (status) => status.subscriptions === 2);
	check(state.peak === 2 && slow.count() === 2);

	step('Releasing the acknowledgement and checking newest-only delivery');
	gate.release();
	await bounded(slow.waitFor('10001', true));
	check(slow.count() === 3);

	step('Filling all four subscription slots and checking refusal of a fifth');
	const third = await observe(files, '10001', true);
	const fourth = await observe(files, '10001', true);
	await waitForStatus(session, (status) => status.subscriptions === 4);
	await expectSubscriptionRefusal(files, 'limit-exceeded');
	step('Disposing three subscriptions and leaving one for reload');
	slow.dispose();
	slow.dispose();
	third.dispose();
	fourth.dispose();
	const remaining = await waitForStatus(session, (status) => status.subscriptions === 1);
	check(remaining.peak === 2 && slow.count() === 3 && gate.failures() === 0);
}
