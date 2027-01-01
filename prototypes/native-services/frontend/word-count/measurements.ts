// Browser-only Vite entry. The two documents share neither state nor an editor thread.
import { check, encoder, wait, type Mode } from '../capture/wire';
import { createConsumer } from './consumer';
import type { Receive } from './control';
import { mountWorkspace } from './workspace';

const token = (n: number) => n.toString(16).padStart(32, '0');
const ack = { v: 1, result: null };
const texts = ['Chapter 42', 'Chapter 42 extra', 'Chapter 42 extra again'];
const now = () => performance.now();
const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));

function outline(size: number) {
	return Array.from({ length: size }, (_, i) => ({ id: token(i + 1), title: `Chapter ${i + 1}` }));
}

function documentText(body: string) {
	const doc = JSON.parse(body);
	check(doc.content.length === 1 && doc.content[0].content.length === 1);
	return doc.content[0].content[0].text as string;
}

type Capture = { attemptId: string; freshness: Mode };
type Pin = { revision: number; frames: number; uploadBytes: number; largestFrame: number };

export async function editor(size: number, analysis: boolean) {
	const chapters = outline(size);
	const records: string[] = [];
	const dirty: Mode[][] = [];
	const timings: { acceptedMs: number; secondFrameMs: number; flushToRequestMs: number }[] = [];
	let inputAt = 0;
	let flushAt = 0;
	let flush: (() => void) | undefined;
	let receive: Receive;
	let receipt = '';
	let pin: Pin;
	let commit = 'b'.repeat(40);
	let positionId = token(1);
	const initialChapterId = token(42);
	const target = document.body;
	const output = document.createElement('output');
	target.append(output);
	async function writer(raw: string) {
		const requestAt = now();
		const message = JSON.parse(raw);
		if (message.op === 'open') {
			const outline = { title: 'Manuscript', chapters, commit, publishedCommit: commit };
			return { v: 1, result: { initialChapterId, positionId, outline } };
		}
		if (message.op === 'chapter') {
			check(message.chapterId === initialChapterId);
			const paragraph = { type: 'paragraph', content: [{ type: 'text', text: texts[0] }] };
			return {
				v: 1,
				result: { document: JSON.stringify({ type: 'doc', content: [paragraph] }) },
			};
		}
		check(
			message.op === 'record' && message.positionId === positionId && message.baseCommit === commit,
		);
		check(message.edits.length === 1 && message.edits[0].id === initialChapterId);
		check(documentText(message.edits[0].document) === texts[records.length + 1]);
		timings[records.length].flushToRequestMs = requestAt - flushAt;
		records.push(raw);
		const parent = commit;
		commit = (records.length === 1 ? 'c' : 'd').repeat(40);
		positionId = token(records.length + 1);
		return { v: 1, result: { positionId, revision: { commit, parent } } };
	}
	async function upload(input: string | Uint8Array) {
		if (typeof input === 'string') {
			const message = JSON.parse(input);
			if (message.op === 'pin') {
				check(message.positionId === positionId);
				pin = { revision: records.length, frames: 0, uploadBytes: 0, largestFrame: 0 };
			}
			return ack;
		}
		pin.frames++;
		pin.uploadBytes += input.byteLength;
		pin.largestFrame = Math.max(pin.largestFrame, input.byteLength);
		const stream = new DataView(input.buffer, input.byteOffset).getUint16(18);
		if (stream === 1) {
			const text = documentText(new TextDecoder().decode(input.subarray(32)));
			check(text === texts[2] && records.length === 1);
			pin.revision = 2;
		}
		return { v: 1, result: { attemptId: attempt, stream, nextOffset: input.byteLength - 32 } };
	}
	const workspace = mountWorkspace(
		target,
		token(500),
		writer,
		upload,
		analysis
			? {
					async send(raw, channel) {
						const message = JSON.parse(raw);
						if (channel) {
							receive = channel;
						}
						if (message.op === 'dirty') {
							dirty.push(message.modes);
						}
						if (message.op === 'received') {
							receipt = message.outcome;
						}
						return ack;
					},
					render({ live, recorded }) {
						output.textContent = [live, recorded].join('/');
					},
				}
			: undefined,
		(run) => {
			if (!flush && inputAt) {
				const acceptedMs = now() - inputAt;
				timings.push({ acceptedMs, secondFrameMs: -1, flushToRequestMs: -1 });
				flush = run;
				inputAt = 0;
				if (timings.length === 1) {
					queueMicrotask(record);
				}
			}
			return true;
		},
	);
	function record() {
		check(!!flush);
		const run = flush;
		flush = undefined;
		flushAt = now();
		run();
	}
	const selector = '[aria-label="Paged chapter"]';
	const deadline = now() + 10000;
	while (!target.querySelector(selector)) {
		check(now() < deadline);
		await frame();
	}
	const view = target.querySelector<HTMLElement>(selector)!;
	await workspace.display?.bind();
	const text = view.querySelector('p')?.firstChild;
	check(text instanceof Text && text.data === texts[0]);
	view.focus();
	document.getSelection()?.collapse(text, text.length);
	let painted: Promise<void> | undefined;
	view.addEventListener('beforeinput', () => {
		const start = now();
		inputAt = start;
		const index = timings.length;
		painted = frame()
			.then(frame)
			.then(() => {
				timings[index].secondFrameMs = now() - start;
			});
	});
	let attempt = '';
	return {
		async capture(notice: Capture) {
			attempt = notice.attemptId;
			const result = await workspace.capture({ v: 1, ...notice });
			check(result.bytes === pin.uploadBytes);
			return pin;
		},
		async deliver(message: unknown) {
			receipt = '';
			await receive(message);
			return receipt;
		},
		async typed(index: number) {
			check(!!painted);
			await painted;
			painted = undefined;
			check(view.textContent === texts[index] && timings.length === index && records.length === 1);
		},
		record,
		async finish() {
			await frame();
			check(
				workspace.loads() === 1 && target.querySelector(selector) === view && records.length === 2,
			);
			check(timings.every((item) => Object.values(item).every((ms) => ms >= 0)));
			if (analysis) {
				check(output.textContent !== '' && dirty.flat().join() === 'live,recorded,live,recorded');
			}
			const selection = document.getSelection();
			check(selection?.isCollapsed === true && selection.anchorOffset === texts[2].length);
			workspace.display?.stop();
			await workspace.destroy();
			return { records, timings };
		},
	};
}

interface Host {
	capture(notice: Capture): Promise<Pin>;
	deliver(message: unknown): Promise<string>;
}

export async function counter(size: number, words: number, host: Host) {
	const chapters = outline(size);
	const suffix = ' word'.repeat(words - 2);
	let serial = 600;
	const fresh = () => token(++serial);
	let hint: Receive;
	let pin: Pin;
	let attemptId: string;
	let mode: Mode;
	let receipt: string;
	let result: PromiseWithResolvers<number>;
	let reads = 0;
	let requests = 0;
	let requestBytes = 0;
	let replyBytes = 0;
	let largestReply = 0;
	let disposed = false;
	async function control(raw: string, channel?: Receive) {
		const message = JSON.parse(raw);
		if (channel) {
			hint = channel;
		}
		if (message.op === 'begin') {
			mode = message.freshness;
			return { v: 1, result: { passId: fresh() } };
		}
		if (message.op === 'complete') {
			check(disposed);
			receipt = await host.deliver({
				v: 1,
				deliveryId: fresh(),
				attemptId,
				passId: message.passId,
				freshness: mode,
				total: message.total,
			});
		}
		return ack;
	}
	async function invoke(_route: string, raw: string) {
		const message = JSON.parse(raw);
		requests++;
		requestBytes += encoder.encode(raw).byteLength;
		if (message.op === 'snapshotContent') {
			attemptId = fresh();
			pin = await host.capture({ attemptId, freshness: mode });
			const entries = chapters.map((chapter, index) => ({
				...chapter,
				contentVersion:
					(mode === 'live' ? 'a' : 'b').repeat(32) + token(index === 41 ? pin.revision : 0),
			}));
			return binary({
				snapshotId: fresh(),
				freshness: mode,
				version: fresh().repeat(2),
				title: 'Manuscript',
				chapters: entries,
			});
		}
		if (message.op === 'readContent') {
			const index = Number.parseInt(message.chapterId, 16) - 1;
			const text = index === 41 ? texts[pin.revision] : chapters[index].title + suffix;
			return binary([{ kind: 'paragraph', runs: [{ text, bold: false, italic: false }] }]);
		}
		check(message.op === 'claimContent' || message.op === 'disposeContent');
		disposed = message.op === 'disposeContent';
		replyBytes += encoder.encode(JSON.stringify(ack)).byteLength;
		return ack;
	}
	const consumer = createConsumer(
		token(501),
		token(502),
		control,
		invoke,
		({ operation, bytes }) => {
			if (operation === 'read') {
				reads++;
			}
			replyBytes += bytes;
			largestReply = Math.max(largestReply, bytes);
		},
		undefined,
		(_, total) => result.resolve(total),
	);
	function binary(result: unknown) {
		return encoder.encode(JSON.stringify({ v: 1, result })).buffer;
	}
	await consumer.bind();
	return {
		reads: () => reads,
		async pass(freshness: Mode) {
			reads = 0;
			requests = 0;
			requestBytes = 0;
			replyBytes = 0;
			largestReply = 0;
			disposed = false;
			result = Promise.withResolvers<number>();
			const started = now();
			await hint({ v: 1, deliveryId: fresh(), modes: [freshness] });
			const total = await wait(started + 60000, () => result.promise, consumer.signal);
			return {
				mode,
				total,
				receipt,
				elapsedMs: now() - started,
				reads,
				requests,
				requestBytes,
				replyBytes,
				largestReply,
				...pin,
			};
		},
		stop: () => consumer.stop(),
	};
}
