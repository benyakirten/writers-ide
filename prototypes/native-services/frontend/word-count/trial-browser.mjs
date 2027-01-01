import assert from 'node:assert/strict';
import { test } from 'node:test';
import { webkit } from '@playwright/test';
import { browserPage, workspaceBuild } from '../../workspace-build.mjs';

// WebKit emits beforeinput for execCommand. Chromium does not.
const assets = await workspaceBuild('word-count/trial-workspace.ts');

async function exercise(trial) {
	const { measuredWorkspace } = await import('/workspace.js');
	const token = (i) => i.toString(16).padStart(32, '0');
	const chapters = Array.from({ length: 100 }, (_, i) => ({
		id: token(i + 1),
		title: `Chapter ${i + 1}`,
	}));
	const initialChapterId = chapters[41].id;
	let positionId = token(1);
	const commit = 'b'.repeat(40);
	const ack = { v: 1, result: null };
	const calls = [];
	const outcomes = [];
	let receive;
	let capture;
	let attemptId;
	let pass = 0;
	const dirty = [];
	const pending = Promise.withResolvers();
	async function writer(raw) {
		const message = JSON.parse(raw);
		calls.push(message);
		if (message.op === 'open') {
			const outline = { title: 'Manuscript', chapters, commit, publishedCommit: commit };
			return { v: 1, result: { initialChapterId, positionId, outline } };
		}
		if (message.op === 'chapter') {
			const paragraph = { type: 'paragraph', content: [{ type: 'text', text: 'Chapter 42' }] };
			const document = JSON.stringify({ type: 'doc', content: [paragraph] });
			return { v: 1, result: { document } };
		}
		if (message.op === 'record') {
			positionId = token(calls.length);
			const revision = { commit: String(calls.length).repeat(40), parent: message.baseCommit };
			return { v: 1, result: { positionId, revision } };
		}
		return ack;
	}
	async function upload(data) {
		if (typeof data === 'string') {
			return ack;
		}
		const stream = new DataView(data.buffer).getUint16(18);
		return { v: 1, result: { attemptId, stream, nextOffset: data.length - 32 } };
	}
	async function pin(freshness) {
		pass++;
		attemptId = token(pass);
		await capture({ v: 1, attemptId, freshness });
	}
	async function result(freshness, total) {
		await receive({
			v: 1,
			deliveryId: token(pass),
			passId: token(pass),
			attemptId,
			freshness,
			total,
		});
	}
	async function refresh(modes) {
		dirty.push(modes);
		if (dirty.length === 1) {
			await result('recorded', 200);
		}
		for (const mode of modes) {
			await pin(mode);
			await result(mode, dirty.length === 1 ? 201 : 202);
		}
		if (pass === 6) {
			await receive({ v: 1, measure: 'drained' });
		}
	}
	async function start() {
		if (trial !== 'idle') {
			await pin('live');
			await result('live', 200);
			await pin('recorded');
		}
		await receive({ v: 1, measure: 'start' });
		if (trial !== 'active') {
			await receive({ v: 1, measure: 'drained' });
		}
	}
	async function display(raw, channel) {
		const message = JSON.parse(raw);
		if (channel) {
			receive = channel;
			setTimeout(() => start().catch(pending.reject), 0);
		} else if (message.op === 'dirty') {
			setTimeout(() => refresh(message.modes).catch(pending.reject), 0);
		} else {
			outcomes.push(message.outcome);
		}
		return ack;
	}
	const ports = {
		writer,
		upload,
		display: () => display,
		enroll: () => async (_, channel) => {
			capture = channel;
			return ack;
		},
	};
	const output = document.createElement('output');
	const target = document.createElement('main');
	document.body.append(output, target);
	const work = measuredWorkspace(target, output, token(500), ports, trial);
	const metrics = await Promise.race([work, pending.promise]);
	return { calls, outcomes, dirty, metrics };
}

for (const trial of ['idle', 'active', 'cancel']) {
	test(`WebKit measured workspace: ${trial}`, { timeout: 15000 }, async () => {
		const browser = await webkit.launch();
		try {
			const { page, errors } = await browserPage(browser, assets);
			await page.goto('https://workspace.invalid/');
			const { calls, outcomes, dirty, metrics } = await page.evaluate(exercise, trial);
			assert.deepEqual(errors, []);
			const offsets = trial === 'cancel' ? [16] : [16, 22];
			assert.deepEqual(
				calls.map((m) => m.op),
				['open', 'chapter', ...offsets.map(() => 'record'), 'close'],
			);
			const endpoint = (offset) => ({
				chapter: calls[1].chapterId,
				block: 0,
				offset,
				affinity: 'before',
			});
			for (const [i, offset] of offsets.entries()) {
				assert.deepEqual(calls[i + 2].caret, {
					before: endpoint(offset - 6),
					after: endpoint(offset),
				});
				const row = metrics.gestures[i];
				assert.equal(row.caret, offset);
				assert.ok(row.acceptUs >= 0 && row.secondFrameUs >= row.acceptUs);
				assert.ok(row.sendUs >= 0 && row.applyUs >= row.sendUs);
			}
			assert.equal(metrics.staleOrder, trial === 'active' ? 'afterApply' : 'none');
			assert.equal(metrics.frames.length, trial === 'idle' ? 0 : trial === 'active' ? 6 : 2);
			assert.deepEqual(
				dirty,
				trial === 'active' ? [['live', 'recorded'], ['live'], ['recorded']] : [],
			);
			assert.deepEqual(
				outcomes,
				trial === 'active'
					? ['shown', 'stale', 'shown', 'shown', 'shown', 'shown']
					: trial === 'cancel'
						? ['shown']
						: [],
			);
		} finally {
			await browser.close();
		}
	});
}
