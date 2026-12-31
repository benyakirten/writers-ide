import { invoke } from '@tauri-apps/api/core';
import { attachNative, type NativePort } from '../../../../src/lib/plugins/native/adapter';
import { attachment } from '../../../../src/lib/plugins/native/replies';
import { bounded, step } from '../fixture';
import { content } from './adapter';
import { denyEditor, run } from './fixture';
import { chapter, count, draft, scenarios, type Scenario } from './scenarios';
import { check, Failure, fields, raw, wait } from './wire';

type Snapshot = Awaited<ReturnType<ReturnType<typeof content>>>;

async function verify(snapshot: Snapshot, number: number, scenario?: Scenario) {
	const blocks = await snapshot.readChapter(chapter(number).id);
	check(blocks.length === 1);
	const block = blocks[0];
	check(block.kind === 'paragraph' && block.runs.length === 1);
	const run = block.runs[0];
	check(!run.bold && !run.italic);
	if (!scenario || number === 2 || number === 3) {
		check(run.text === `Recorded ${number}`);
		return;
	}
	const { first, unit, copies } = draft(scenario, number);
	check(run.text.length === first.length + copies * unit.length && run.text.startsWith(first));
	for (let index = 0; index < copies; index++) {
		check(run.text.startsWith(unit, first.length + index * unit.length));
	}
}

async function cancelRead(handle: Snapshot) {
	const controller = new AbortController();
	const pending = handle.readChapter(chapter(2).id, controller.signal);
	const started = performance.now();
	controller.abort();
	try {
		await pending;
	} catch (error) {
		check(error instanceof Failure && error.message === 'cancelled');
		step(`Local read cancellation: ${(performance.now() - started).toFixed(1)} ms`);
		return;
	}
	throw new Error('Cancelled read delivered');
}

async function exercise(snapshot: ReturnType<typeof content>, scenario?: Scenario) {
	step(`Checking ${scenario ?? 'recorded'} snapshot`);
	const handle = await snapshot(scenario ? 'live' : 'recorded');
	try {
		check(handle.title === 'Manuscript' && handle.chapters.length === count(scenario));
		for (const [index, item] of handle.chapters.entries()) {
			const expected = chapter(index + 1);
			check(item.id === expected.id && item.title === expected.title);
		}
		if (scenario === 'unicode') {
			await cancelRead(handle);
		}
		await verify(handle, 1, scenario);
		await verify(handle, 3, scenario);
		if (scenario === 'many') {
			await verify(handle, 4, scenario);
			await verify(handle, 100, scenario);
		}
		return handle.chapters;
	} finally {
		await handle.dispose();
	}
}

void run(async (session, context) => {
	const { round, offer } = fields(context, 'session', 'offer', 'round');
	check(round === 1 || round === 2);
	await denyEditor(session);
	step(`Round ${round}: attaching and confirming`);
	let credential: string | undefined;
	const port: NativePort = {
		async invoke(route, raw) {
			check(route === 'plugin_activation');
			const reply = await bounded(invoke(route, { raw }));
			if (JSON.parse(raw).op === 'attach') {
				credential = attachment(reply).credential;
			}
			return reply;
		},
		message: (code) => code,
		reportListenerError() {},
	};
	const activation = await attachNative(port, offer);
	await activation.confirm();
	try {
		check(credential !== undefined);
		const snapshot = content(
			credential,
			(route, raw) => invoke(route, { raw }),
			({ operation, elapsed, bytes }) => {
				step(`${operation}: ${elapsed.toFixed(1)} ms, ${bytes} response bytes`);
			},
		);
		if (round === 1) {
			step('Checking file-only refusal');
			try {
				const message = raw(
					{ op: 'snapshotContent', credential, requestId: '1', freshness: 'live' },
					65536,
				);
				await wait(performance.now() + 10_000, () => invoke('plugin_request', { raw: message }));
			} catch (error) {
				check(error instanceof Failure && error.message === 'permission-denied');
				return 'reload';
			}
			throw new Error('Unexpected content access');
		}
		const first = await exercise(snapshot, scenarios[0]);
		await exercise(snapshot);
		for (const scenario of scenarios.slice(1)) {
			const next = await exercise(snapshot, scenario);
			check(first[0].contentVersion !== next[0].contentVersion);
			check(first[2].contentVersion === next[2].contentVersion);
		}
		return 'passed';
	} finally {
		await activation.end();
	}
});
