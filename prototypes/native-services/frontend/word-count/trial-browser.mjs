import assert from 'node:assert/strict';
import { test } from 'node:test';
import { webkit } from '@playwright/test';
import { browserPage, workspaceBuild } from '../../workspace-build.mjs';

// WebKit emits beforeinput for execCommand. Chromium does not.
const assets = await workspaceBuild('word-count/trial-workspace.ts');

const manuscriptTests = process.env.WIDE_TEST_MANUSCRIPT === '1';
const prose = Array(54).fill('example').join(' ');

async function exercise({ trial, offsetMs, observe, workload, paragraphText }) {
	const base = workload === 'manuscript' ? 200_000 : 200;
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
	// Shift only the simulated reply that gates edit two. The first gesture also
	// awaits two frames, so release the reply after those frames have passed.
	const clock = {};
	// Count frame boundaries independently of the script's reported durations.
	let frames = 0;
	if (workload === 'manuscript') {
		clock.inputs = [];
		function advance() {
			frames++;
			if (clock.inputs.length < (trial === 'cancel' ? 1 : 2)) {
				requestAnimationFrame(advance);
			}
		}
		requestAnimationFrame(advance);
		document.addEventListener('beforeinput', () => clock.inputs.push(frames), true);
	}
	let records = 0;
	const frame = () =>
		new Promise((resolve) => requestAnimationFrame(() => resolve(performance.now())));
	async function releaseCheckpoint() {
		clock.anchor = await frame();
		if (offsetMs) {
			await new Promise((resolve) => setTimeout(resolve, offsetMs));
		}
		clock.release = performance.now();
	}
	async function observeFrames() {
		clock.input = performance.now();
		clock.first = await frame();
		clock.second = await frame();
	}
	if (observe) {
		let inputs = 0;
		document.addEventListener(
			'beforeinput',
			() => {
				inputs++;
				if (inputs === 2) {
					void observeFrames();
				}
			},
			true,
		);
	}
	async function writer(raw) {
		const message = JSON.parse(raw);
		calls.push(message);
		if (message.op === 'open') {
			const outline = { title: 'Manuscript', chapters, commit, publishedCommit: commit };
			return { v: 1, result: { initialChapterId, positionId, outline } };
		}
		if (message.op === 'chapter') {
			const paragraph = { type: 'paragraph', content: [{ type: 'text', text: 'Chapter 42' }] };
			const content = [paragraph];
			if (paragraphText) {
				const block = { type: 'paragraph', content: [{ type: 'text', text: paragraphText }] };
				content.push(...Array(37).fill(block));
			}
			const document = JSON.stringify({ type: 'doc', content });
			return { v: 1, result: { document } };
		}
		if (message.op === 'record') {
			records++;
			if (offsetMs !== undefined && records === 1) {
				await frame();
				await frame();
				if (trial === 'idle') {
					await releaseCheckpoint();
				}
			}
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
			await result('recorded', base);
		}
		for (const mode of modes) {
			await pin(mode);
			await result(mode, base + (dirty.length === 1 ? 1 : 2));
		}
		if (pass === 6) {
			await receive({ v: 1, measure: 'drained' });
		}
	}
	async function start() {
		if (trial !== 'idle') {
			await pin('live');
			await result('live', base);
			await pin('recorded');
		}
		if (clock.inputs) {
			clock.start = frames;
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
			if (clock.inputs && pass === 4) {
				clock.checkpoint = frames;
			}
			if (offsetMs !== undefined && message.op === 'received' && pass === 4) {
				await releaseCheckpoint();
			}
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
	const work = measuredWorkspace(target, output, token(500), ports, trial, undefined, workload);
	const metrics = await Promise.race([work, pending.promise]);

	return { calls, outcomes, dirty, metrics, clock };
}

async function run(page, errors, trial, schedule, workload = 'small') {
	await page.goto('https://workspace.invalid/');
	const { calls, outcomes, dirty, metrics, clock } = await page.evaluate(exercise, {
		trial,
		workload,
		paragraphText: workload === 'manuscript' ? prose : undefined,
		observe: schedule !== undefined,
		offsetMs: schedule === 'original' ? undefined : schedule,
	});
	assert.deepEqual(errors, []);
	const offsets = trial === 'cancel' ? [16] : [16, 22];
	if (workload === 'manuscript') {
		assert.equal(clock.inputs.length, offsets.length);
		assert.ok(clock.inputs[0] > clock.start);
		if (trial !== 'cancel') {
			// Edit one awaits its two measured frames. Edit two needs a new frame after that.
			assert.ok(clock.inputs[1] >= clock.inputs[0] + 3);
			if (trial === 'active') {
				assert.ok(clock.inputs[1] > clock.checkpoint);
			}
		}
	}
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
		if (workload === 'manuscript') {
			assert.ok(Number.isInteger(row.firstFrameUs) && Number.isInteger(row.frameGapUs));
			assert.ok(row.acceptUs <= row.firstFrameUs && row.firstFrameUs <= row.secondFrameUs);
			assert.ok(row.frameGapUs >= 0);
			assert.ok(Math.abs(row.firstFrameUs + row.frameGapUs - row.secondFrameUs) <= 1);
			const { edits } = calls[i + 2];
			assert.equal(edits.length, 1);
			assert.equal(edits[0].id, calls[1].chapterId);
			const paragraph = (text) => ({ type: 'paragraph', content: [{ type: 'text', text }] });
			const title = i === 0 ? 'Chapter 42 extra' : 'Chapter 42 extra again';
			assert.deepEqual(JSON.parse(edits[0].document), {
				type: 'doc',
				content: [paragraph(title), ...Array(37).fill(paragraph(prose))],
			});
		} else {
			assert.ok(!Object.hasOwn(row, 'firstFrameUs') && !Object.hasOwn(row, 'frameGapUs'));
		}
	}
	assert.equal(metrics.staleOrder, trial === 'active' ? 'afterApply' : 'none');
	assert.equal(metrics.frames.length, trial === 'idle' ? 0 : trial === 'active' ? 6 : 2);
	assert.deepEqual(dirty, trial === 'active' ? [['live', 'recorded'], ['live'], ['recorded']] : []);
	assert.deepEqual(
		outcomes,
		trial === 'active'
			? ['shown', 'stale', 'shown', 'shown', 'shown', 'shown']
			: trial === 'cancel'
				? ['shown']
				: [],
	);

	return { metrics, clock };
}

for (const trial of ['idle', 'active', 'cancel']) {
	test(`WebKit measured workspace: ${trial}`, { timeout: 15000 }, async () => {
		const browser = await webkit.launch();
		try {
			const { page, errors } = await browserPage(browser, assets);
			await run(page, errors, trial);
		} finally {
			await browser.close();
		}
	});
}

if (manuscriptTests) {
	for (const trial of ['idle', 'active', 'cancel']) {
		test(`WebKit manuscript workspace: ${trial}`, { timeout: 80000 }, async () => {
			const browser = await webkit.launch();
			try {
				const { page, errors } = await browserPage(browser, assets);
				await run(page, errors, trial, undefined, 'manuscript');
			} finally {
				await browser.close();
			}
		});
	}
	test('WebKit rejects chapter loads from the opposite workload', { timeout: 15000 }, async () => {
		const browser = await webkit.launch();
		try {
			const { page, errors } = await browserPage(browser, assets);
			for (const workload of ['small', 'manuscript']) {
				await page.goto('https://workspace.invalid/');
				const paragraphText = workload === 'small' ? prose : undefined;
				await assert.rejects(
					page.evaluate(exercise, { trial: 'idle', workload, paragraphText }),
					/Invalid capture exchange/,
				);
				assert.deepEqual(errors, []);
			}
		} finally {
			await browser.close();
		}
	});
}

function sample({ metrics, clock }, schedule) {
	const { anchor, release, input, first, second } = clock;
	assert.ok(input <= first && first <= second);
	if (schedule === 'original') {
		assert.equal(anchor, undefined);
	} else {
		assert.ok(anchor <= release && release <= input);
	}
	const edit = metrics.gestures[1];
	assert.ok(edit.focused && edit.visible);
	return {
		start: schedule === 'original' ? null : input - anchor,
		accept: edit.acceptUs / 1000,
		first: first - input,
		gap: second - first,
		total: edit.secondFrameUs / 1000,
	};
}

// Use every schedule order once and alternate which trial goes first.
// Assert ordering and workload, not performance thresholds on a shared machine.
test(
	'WebKit second edit: matched and shifted checkpoint release',
	{ timeout: 60000 },
	async (t) => {
		const browser = await webkit.launch();
		try {
			const { page, errors } = await browserPage(browser, assets);
			const schedules = ['original', 0, 8];
			for (let block = 0; block < 6; block++) {
				const order = block % 2 ? schedules.toReversed() : schedules;
				const trials = block % 2 ? ['active', 'idle'] : ['idle', 'active'];
				for (const schedule of order) {
					const pair = {};
					for (const trial of trials) {
						const result = await run(page, errors, trial, schedule);
						pair[trial] = sample(result, schedule);
					}
					t.diagnostic(JSON.stringify({ block: block + 1, schedule, ...pair }));
				}
				if (block % 2) {
					const first = schedules.shift();
					schedules.push(first);
				}
			}
		} finally {
			await browser.close();
		}
	},
);
