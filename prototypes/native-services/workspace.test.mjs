import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { chromium, webkit } from '@playwright/test';
import { workspaceBuild } from './workspace-build.mjs';

const config = readFileSync(new URL('./src-tauri/tauri.conf.json', import.meta.url), 'utf8');
const { csp } = JSON.parse(config).app.security;
const assets = await workspaceBuild();

async function start(initial = false) {
	const { mountWorkspace, initialWorkspace } = await import('/workspace.js');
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
		if (op === 'record') {
			await held.promise;
			positionId = '2'.repeat(32);
			return { v, result: { positionId, revision: { commit: 'c'.repeat(40), parent: seed } } };
		}
		if (op === 'move' && message.direction.kind === 'undo') {
			positionId = '3'.repeat(32);
			const visit = {
				current: outline,
				changed: [initialChapterId],
				bodies: { [initialChapterId]: body },
			};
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
			if (initial && changes.length === 2) {
				await held.promise;
			}
		}
		return { v: 1, result: null };
	}
	if (initial) {
		let capture;
		const target = document.createElement('main');
		document.body.append(target);
		const done = initialWorkspace(target, output, session, {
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
		async function result(freshness, index) {
			const attemptId = String(index).padStart(32, '0');
			await capture({ v: 1, attemptId, freshness });
			const deliveryId = String(index).padStart(32, 'a');
			const passId = String(index).padStart(32, 'b');
			await receive({ v: 1, deliveryId, passId, attemptId, freshness, total: 200 });
		}
		return { done, bound: () => !!receive, result, calls, changes, release: held.resolve, mounted };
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
		`${engine.name()}: initial workspace waits for both shown receipts before Close`,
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
				await app.done;
			});
			assert.deepEqual(await app.evaluate((app) => app.calls.map((m) => m.op)), [
				'open',
				'chapter',
				'close',
			]);
			assert.equal(await app.evaluate((app) => app.mounted.size), 1);
			assert.equal(await page.locator('output').textContent(), '');
			assert.deepEqual(errors, []);
		},
	);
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
