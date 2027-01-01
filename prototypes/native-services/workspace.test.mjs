import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { chromium, webkit } from '@playwright/test';
import { workspaceBuild } from './workspace-build.mjs';

const config = readFileSync(new URL('./src-tauri/tauri.conf.json', import.meta.url), 'utf8');
const { csp } = JSON.parse(config).app.security;
const assets = await workspaceBuild();

async function start(scripted = false) {
	const { mountWorkspace, incrementalWorkspace, scriptedEdits } = await import('/workspace.js');
	const session = 'a'.repeat(32);
	const seed = 'b'.repeat(40);
	const chapters = Array.from({ length: 100 }, (_, index) => ({
		id: (index + 1).toString(16).padStart(32, '0'),
		title: `Chapter ${index + 1}`,
	}));
	const initialChapterId = chapters[41].id;
	const outline = { title: 'Manuscript', commit: seed, chapters };
	const body = JSON.stringify({
		type: 'doc',
		content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Chapter 42' }] }],
	});
	const calls = [];
	const controls = [];
	const streams = [];
	let positionId = '1'.repeat(32);
	const held = Promise.withResolvers();
	const history = [{ outline, documents: { [initialChapterId]: body } }];
	let active = 0;
	const commits = ['c', 'd', 'e', 'f', 'a'];
	async function writer(raw) {
		const message = JSON.parse(raw);
		calls.push(message);
		const { op, v } = message;
		if (message.session !== session || message.operationId !== String(calls.length) || v !== 1) {
			throw new Error('Invalid writer envelope');
		}
		if (op === 'open') {
			return {
				v,
				result: { positionId, initialChapterId, outline: { ...outline, publishedCommit: seed } },
			};
		}
		if (op === 'close') {
			return { v, result: null };
		}
		if (message.positionId !== positionId) {
			throw new Error('Wrong position');
		}
		if (op === 'chapter' && message.chapterId === initialChapterId) {
			return { v, result: { document: body } };
		}
		const base = history[active];
		if (message.baseCommit !== base.outline.commit) {
			throw new Error('Wrong revision');
		}
		positionId = (calls.length - 1).toString(16).repeat(32);
		if (op === 'record') {
			await held.promise;
			const commit = commits.shift().repeat(40);
			const revision = { commit, parent: message.baseCommit };
			const documents = { ...base.documents };
			for (const edit of message.edits) {
				documents[edit.id] = edit.document;
			}
			active++;
			history.splice(active, history.length, {
				outline: { ...outline, chapters: message.chapters, commit },
				documents,
				changed: message.edits.map((edit) => edit.id),
				caret: message.caret,
			});
			return { v, result: { positionId, revision } };
		}
		if (op === 'move') {
			const undo = message.direction.kind === 'undo';
			active += undo ? -1 : 1;
			const target = history[active];
			const { changed, caret } = undo ? base : target;
			const bodies = {};
			for (const id of message.loaded) {
				if (changed.includes(id) && target.documents[id]) {
					bodies[id] = target.documents[id];
				}
			}
			const visit = { current: target.outline, changed, bodies };
			if (caret) {
				visit.caret = caret;
			}
			return { v, result: { positionId, visit } };
		}
		throw new Error('Unexpected writer operation');
	}
	let attemptId;
	async function upload(input) {
		if (typeof input === 'string') {
			const message = JSON.parse(input);
			controls.push(message);
			attemptId = message.attemptId;
			return { v: 1, result: null };
		}
		const header = new DataView(input.buffer);
		const stream = header.getUint16(18);
		streams.push(JSON.parse(new TextDecoder().decode(input.subarray(32))));
		return { v: 1, result: { attemptId, stream, nextOffset: input.length - 32 } };
	}
	const mounted = new Set();
	const observer = new MutationObserver(() => {
		for (const editor of document.querySelectorAll('[aria-label="Paged chapter"]')) {
			mounted.add(editor);
		}
	});
	observer.observe(document.body, { childList: true, subtree: true });
	const output = document.createElement('output');
	document.body.append(output);
	const changes = [];
	let receive;
	async function send(raw, channel) {
		if (channel) {
			receive = channel;
		} else {
			changes.push(JSON.parse(raw));
			if (scripted && changes.length === 2) {
				await held.promise;
			}
		}
		return { v: 1, result: null };
	}
	if (scripted === 'off') {
		held.resolve();
		const edits = scriptedEdits(writer);
		const workspace = mountWorkspace(
			document.body,
			session,
			edits.writer,
			upload,
			undefined,
			edits.holdRecording,
		);
		async function run() {
			const editor = document.querySelector('[aria-label="Paged chapter"]');
			await edits.append(editor, 0);
			await edits.startFirst();
			await edits.append(editor, 1);
			edits.applyFirst();
			edits.record();
		}
		return { run, workspace, calls, controls };
	}
	if (scripted) {
		let capture;
		const target = document.createElement('main');
		document.body.append(target);
		const done = incrementalWorkspace(target, output, session, {
			writer,
			upload,
			enroll: () => async (raw, channel) => {
				const message = JSON.parse(raw);
				if (message.op !== 'enroll' || message.session !== session) {
					throw new Error('Missing capture enrollment');
				}
				capture = channel;
				return { v: 1, result: null };
			},
			display: () => send,
		});
		let failure;
		done.catch((error) => {
			failure = error;
		});
		function dirtyCount() {
			if (failure) {
				const operations = calls.map((m) => m.op);
				throw new Error(`${failure.stack}; calls: ${operations}, mounts: ${mounted.size}`);
			}
			return changes.filter((m) => m.op === 'dirty').length;
		}
		async function result(freshness, index, total = 200) {
			const attemptId = String(index).padStart(32, '0');
			await capture({ v: 1, attemptId, freshness });
			const deliveryId = String(index).padStart(32, 'a');
			const passId = String(index).padStart(32, 'b');
			await receive({ v: 1, deliveryId, passId, attemptId, freshness, total });
		}
		return {
			done,
			streams,
			controls,
			dirtyCount,
			bound: () => !!receive,
			result,
			calls,
			changes,
			release: held.resolve,
			mounted,
		};
	}
	const workspace = mountWorkspace(document.body, session, writer, upload, {
		send,
		render({ live, recorded }) {
			output.textContent = [live, recorded].join('/');
		},
	});
	function deliver(freshness, total) {
		const deliveryId = String(next).padStart(32, 'a');
		const passId = String(next).padStart(32, 'b');
		return receive({ v: 1, deliveryId, passId, attemptId, freshness, total });
	}
	let next = 0;
	function capture(freshness) {
		next++;
		return workspace.capture({ v: 1, attemptId: String(next).padStart(32, '0'), freshness });
	}
	return {
		workspace,
		capture,
		calls,
		controls,
		streams,
		release: held.resolve,
		failRecord: () => held.reject(new Error('Recording failed')),
		mounted,
		observer,
		deliver,
		changes,
	};
}

async function workspacePage(t, engine) {
	const browser = await engine.launch();
	t.after(() => browser.close());
	const page = await browser.newPage();
	page.setDefaultTimeout(8000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(error.message));
	await page.route('**/*', (route) => {
		const path = new URL(route.request().url()).pathname;
		if (path === '/') {
			return route.fulfill({
				contentType: 'text/html',
				headers: { 'Content-Security-Policy': csp },
				body: '<!doctype html><link rel="stylesheet" href="/workspace.css"><body></body>',
			});
		}
		const asset = assets.find((item) => `/${item.fileName}` === path);
		if (!asset) {
			return route.abort();
		}
		return asset.type === 'chunk'
			? route.fulfill({ contentType: 'text/javascript', body: asset.code })
			: route.fulfill({ contentType: 'text/css', body: asset.source });
	});
	return { page, errors };
}

for (const engine of [chromium, webkit]) {
	test(
		`${engine.name()}: overlapping edits preserve recording groups and outline changes follow history`,
		{ timeout: 45000 },
		async (t) => {
			const { page, errors } = await workspacePage(t, engine);
			await page.goto('https://workspace.invalid/');
			const app = await page.evaluateHandle(start, true);
			await page.waitForFunction((app) => app.bound(), app);
			await app.evaluate((app) => app.result('live', 1));
			await app.evaluate((app) => {
				app.pending = app.result('recorded', 2);
			});
			await page.waitForFunction((app) => app.changes.length === 2, app);
			assert.equal(await page.locator('output').textContent(), 'Live: 200 · Recorded: 200');
			assert.deepEqual(await app.evaluate((app) => app.changes.map((m) => m.outcome)), [
				'shown',
				'shown',
			]);
			assert.deepEqual(await app.evaluate((app) => app.calls.map((m) => m.op)), [
				'open',
				'chapter',
			]);
			await app.evaluate(async (app) => {
				app.release();
				await app.pending;
			});
			async function refresh(index, modes, total) {
				await page.waitForFunction(({ app, index }) => app.dirtyCount() >= index, { app, index });
				const dirty = await app.evaluate(
					(app, index) => app.changes.filter((m) => m.op === 'dirty')[index - 1],
					index,
				);
				assert.deepEqual(dirty.modes, modes);
				for (const mode of modes) {
					await app.evaluate(
						(app, { mode, total }) => app.result(mode, app.controls.length + 1, total),
						{ mode, total },
					);
				}
			}
			await page.waitForFunction((app) => app.changes.length === 3, app);
			assert.equal(await page.locator('output').textContent(), 'Live: – · Recorded: 200');
			assert.equal(await app.evaluate((app) => app.calls.length), 2);
			await refresh(1, ['live'], 201);
			await page.waitForFunction(
				(app) => app.changes.filter((m) => m.op === 'dirty').length === 2,
				app,
			);
			assert.equal(await page.locator('output').textContent(), '');
			assert.equal(
				await page.getByLabel('Paged chapter', { exact: true }).textContent(),
				'Chapter 42 extra again',
			);
			assert.equal(await app.evaluate((app) => app.calls.length), 3);
			await refresh(2, ['live'], 202);
			assert.equal(await page.locator('output').textContent(), 'Live: 202 · Recorded: –');
			await refresh(3, ['recorded'], 201);
			await refresh(4, ['recorded'], 202);
			await refresh(5, ['live', 'recorded'], 201);
			await refresh(6, ['live', 'recorded'], 202);
			for (let index = 7; index <= 11; index++) {
				await refresh(index, ['live', 'recorded'], 202);
			}
			await app.evaluate((app) => app.done);
			assert.deepEqual(
				await app.evaluate((app) => app.calls.map((m) => m.direction?.kind ?? m.op)),
				[
					'open',
					'chapter',
					'record',
					'record',
					'undo',
					'redo',
					'record',
					'record',
					'record',
					'undo',
					'redo',
					'close',
				],
			);
			const pins = await app.evaluate((app) => app.controls.filter((m) => m.op === 'pin'));
			assert.deepEqual(
				pins.map((m) => m.positionId),
				[
					'1',
					'1',
					'1',
					'2',
					'2',
					'3',
					'4',
					'4',
					'5',
					'5',
					'6',
					'6',
					'7',
					'7',
					'8',
					'8',
					'9',
					'9',
					'a',
					'a',
				].map((n) => n.repeat(32)),
			);
			assert.deepEqual(
				pins.filter((m) => m.sequence).map((m) => m.sequence),
				['0', '1', '2', '3', '4', '5', '6', '7', '8', '9'],
			);
			const records = await app.evaluate((app) => app.calls.filter((m) => m.op === 'record'));
			const drafts = await app.evaluate((app) =>
				app.streams.filter((stream) => stream.type === 'doc'),
			);
			assert.deepEqual(
				drafts.map((draft) => draft.content[0].content[0].text),
				['Chapter 42 extra', 'Chapter 42 extra again'],
			);
			assert.deepEqual(
				records.slice(0, 2).map((record) => JSON.parse(record.edits[0].document)),
				drafts,
			);
			assert.deepEqual(
				records.map((record) => record.baseCommit),
				['b', 'c', 'd', 'e', 'f'].map((digit) => digit.repeat(40)),
			);
			const [, typed, renamed, moved, added] = records;
			const expected = structuredClone(typed.chapters);
			const original = expected[41].id;
			expected[41].title = 'Revised chapter';
			assert.deepEqual(renamed.chapters, expected);
			assert.deepEqual(renamed.edits, []);
			[expected[41], expected[42]] = [expected[42], expected[41]];
			assert.deepEqual(moved.chapters, expected);
			assert.deepEqual(moved.edits, []);
			assert.equal(added.edits.length, 1);
			const { id, document } = added.edits[0];
			assert.match(id, /^[0-9a-f]{32}$/);
			assert.ok(!expected.some((chapter) => chapter.id === id));
			expected.splice(43, 0, { id, title: 'Chapter 101' });
			assert.deepEqual(added.chapters, expected);
			assert.deepEqual(JSON.parse(document), { type: 'doc', content: [{ type: 'paragraph' }] });
			assert.equal(added.caret.before.chapter, original);
			assert.deepEqual(added.caret.after, { chapter: id, block: 0, offset: 0, affinity: 'after' });
			const loaded = await app.evaluate((app) =>
				app.calls.filter((m) => m.op === 'move').map((m) => m.loaded),
			);
			assert.deepEqual(loaded, [[original], [original], [original, id], [original]]);
			assert.equal(await app.evaluate((app) => app.mounted.size), 6);
			assert.equal(await page.locator('output').textContent(), '');

			await page.reload();
			const off = await page.evaluateHandle(start, 'off');
			await page.getByLabel('Paged chapter', { exact: true }).waitFor();
			await off.evaluate((app) => app.run());
			await page.getByText('Project files are out of date.', { exact: true }).waitFor();
			assert.deepEqual(await off.evaluate((app) => app.calls.slice(2)), records.slice(0, 2));
			assert.deepEqual(await off.evaluate((app) => app.controls), []);
			await off.evaluate((app) => app.workspace.destroy());
			assert.deepEqual(errors, []);
		},
	);
	for (const fault of ['rejected', 'timed out']) {
		test(
			`${engine.name()}: ${fault} recording clears counts until reopen`,
			{ timeout: 45000 },
			async (t) => {
				const { page, errors } = await workspacePage(t, engine);
				const time = new Date('2026-01-01T00:00:00Z');
				await page.clock.install({ time });
				await page.goto('https://workspace.invalid/');
				const app = await page.evaluateHandle(start);
				const editor = page.getByLabel('Paged chapter', { exact: true });
				await editor.waitFor();
				await app.evaluate((app) => app.workspace.display.bind());
				await app.evaluate(async (app) => {
					await app.capture('recorded');
					await app.deliver('recorded', 200);
				});
				await editor.locator('p').first().click();
				await page.clock.pauseAt(new Date(time.getTime() + 60000));
				await page.keyboard.press('x');
				await app.evaluate(async (app) => {
					await app.capture('live');
					await app.deliver('live', 200);
					await app.capture('live');
				});
				const output = page.locator('output');
				assert.equal(await output.textContent(), '200/200');
				await page.clock.runFor(400);
				await page.waitForFunction((app) => app.calls.length === 3, app);
				assert.equal(await output.textContent(), '200/');
				if (fault === 'rejected') {
					await app.evaluate((app) => app.failRecord());
				} else {
					await page.clock.fastForward(30000);
				}
				await page.getByText(/Could not confirm recording the revision/).waitFor();
				assert.equal(await output.textContent(), '/');
				assert.match(await editor.textContent(), /x/);
				assert.equal(await app.evaluate((app) => app.workspace.display.signal.aborted), true);
				// Even a successful late writer reply must not restore the old pin or retry the write.
				await app.evaluate((app) => app.release());
				await assert.rejects(app.evaluate((app) => app.deliver('live', 200)));
				await page.clock.fastForward(31000);
				for (const mode of ['live', 'recorded']) {
					await assert.rejects(app.evaluate((app, mode) => app.capture(mode), mode));
				}
				assert.equal(await output.textContent(), '/');
				await page.clock.resume();
				await page.getByRole('button', { name: 'Close Project' }).click();
				await page.getByRole('button', { name: 'Close Anyway' }).click();
				await page.getByText('Fixture closed').waitFor();
				assert.deepEqual(await app.evaluate((app) => app.calls.map((call) => call.op)), [
					'open',
					'chapter',
					'record',
					'close',
				]);
				await app.evaluate((app) => {
					app.observer.disconnect();
					return app.workspace.destroy();
				});
				assert.deepEqual(errors, []);
			},
		);
	}
	test(
		`${engine.name()}: paged editor captures accepted text without loading neighbors`,
		{ timeout: 45000 },
		async (t) => {
			const { page, errors } = await workspacePage(t, engine);
			const time = new Date('2026-01-01T00:00:00Z');
			await page.clock.install({ time });
			await page.goto('https://workspace.invalid/');
			const app = await page.evaluateHandle(start);
			const editor = page.getByLabel('Paged chapter', { exact: true });
			await editor.waitFor();
			assert.equal(await editor.count(), 1);
			assert.equal(await editor.textContent(), 'Chapter 42');
			await app.evaluate((app) => app.workspace.display.bind());
			await editor.locator('p').first().click();
			await page.clock.pauseAt(new Date(time.getTime() + 60000));
			await page.keyboard.press('x');
			const live = await app.evaluate((app) => app.capture('live'));
			assert.equal(live.sequence, 1);
			assert.deepEqual(await app.evaluate((app) => app.changes[0].modes), ['live']);
			await app.evaluate((app) => app.deliver('live', 200));
			assert.equal(await page.locator('output').textContent(), '200/');
			const [plan, draft] = await app.evaluate((app) => app.streams);
			assert.deepEqual(plan, { edits: [(42).toString(16).padStart(32, '0')] });
			assert.match(draft.content[0].content[0].text, /x/);
			assert.deepEqual(await app.evaluate((app) => app.calls.map((call) => call.op)), [
				'open',
				'chapter',
			]);
			assert.equal(await app.evaluate((app) => app.workspace.loads()), 1);
			assert.equal(await app.evaluate((app) => app.mounted.size), 1);
			assert.equal(await editor.count(), 1);
			await page.clock.runFor(400);
			await page.waitForFunction((app) => app.calls.length === 3, app);
			await app.evaluate((app) => {
				app.pending = app.capture('recorded');
			});
			assert.equal(await app.evaluate((app) => app.controls.length), 2);
			const recorded = await app.evaluate((app) => {
				app.release();
				return app.pending;
			});
			assert.equal(recorded.bytes, 0);
			await app.evaluate((app) => app.deliver('recorded', 200));
			assert.equal(await page.locator('output').textContent(), '200/200');
			assert.equal(await app.evaluate((app) => app.controls[2].positionId), '2'.repeat(32));
			assert.deepEqual(
				await app.evaluate((app) => JSON.parse(app.calls[2].edits[0].document)),
				draft,
			);
			await page.clock.resume();
			await page.getByRole('button', { name: 'Undo Revision' }).click();
			await page.waitForFunction(
				() => document.querySelector('[aria-label="Paged chapter"]')?.textContent === 'Chapter 42',
			);
			const undo = await app.evaluate((app) => app.capture('live'));
			assert.equal(undo.sequence, 2);
			assert.equal(await page.locator('output').textContent(), '/');
			await page.keyboard.press('y');
			await app.evaluate((app) => app.deliver('live', 200));
			assert.equal(await app.evaluate((app) => app.changes.at(-1).outcome), 'stale');
			assert.equal(await page.locator('output').textContent(), '/');
			assert.equal(await app.evaluate((app) => app.controls[4].positionId), '3'.repeat(32));
			await page.getByRole('button', { name: 'Close Project' }).click();
			await page.getByText('Fixture closed').waitFor();
			await assert.rejects(app.evaluate((app) => app.capture('live')));
			assert.deepEqual(await app.evaluate((app) => app.calls.map((call) => call.op)), [
				'open',
				'chapter',
				'record',
				'move',
				'record',
				'close',
			]);
			await app.evaluate((app) => {
				app.observer.disconnect();
				return app.workspace.destroy();
			});
			assert.deepEqual(errors, []);
		},
	);
}
