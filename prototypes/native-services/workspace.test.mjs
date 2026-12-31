import assert from 'node:assert/strict';
import { test } from 'node:test';
import { chromium, webkit } from '@playwright/test';
import { workspaceBuild } from './workspace-build.mjs';

const assets = await workspaceBuild();

async function start() {
	const { mountWorkspace } = await import('/workspace.js');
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
	const workspace = mountWorkspace(document.body, session, writer, upload, {
		async send(raw, channel) {
			if (channel) {
				receive = channel;
			} else {
				changes.push(JSON.parse(raw));
			}
			return { v: 1, result: null };
		},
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

for (const engine of [chromium, webkit]) {
	test(
		`${engine.name()}: paged editor captures accepted text without loading neighbors`,
		{ timeout: 45000 },
		async (t) => {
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
