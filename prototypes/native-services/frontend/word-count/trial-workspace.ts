import { tick } from 'svelte';
import { ack } from '../../../../src/lib/plugins/native/replies';
import { check, Failure, raw, wait } from '../capture/wire';
import { elapsed, initialTotal, scenario, type Trial, type Workload } from './trial';
import { editorTrial } from './trial-display';
import type { Progress } from './progress';
import { click, mountWorkspace, texts, type WorkspacePort } from './workspace';

const selector = '[aria-label="Paged chapter"]';
const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));

function caret(view: HTMLElement, index: number, workload: Workload) {
	const selection = document.getSelection();
	const text = view.querySelector('p')?.firstChild;
	check(text instanceof Text && text.data === texts[index]);
	check(
		workload === 'manuscript'
			? view.querySelectorAll('p').length > 1
			: view.textContent === text.data,
	);
	check(
		selection?.isCollapsed === true &&
			selection.anchorNode === text &&
			selection.anchorOffset === text.length,
	);
	return text.length;
}

async function manuscriptFrames(at: number) {
	await frame();
	const first = performance.now();
	await frame();
	const second = performance.now();
	const firstFrameUs = elapsed(at, first);
	const frameGapUs = elapsed(first, second);
	const secondFrameUs = elapsed(at, second);
	check(firstFrameUs <= secondFrameUs && Math.abs(firstFrameUs + frameGapUs - secondFrameUs) <= 1);
	return { firstFrameUs, frameGapUs, secondFrameUs };
}

function gesture(view: HTMLElement, index: number, workload: Workload, progress?: Progress) {
	const accepted = Promise.withResolvers<void>();
	const applied = Promise.withResolvers<void>();
	let input:
		| {
				at: number;
				focused: boolean;
				visible: boolean;
				painted: Promise<number> | ReturnType<typeof manuscriptFrames>;
		  }
		| undefined;
	let callback: (() => void) | undefined;
	let acceptUs: number | undefined;
	let recording: number | undefined;
	let sendUs: number | undefined;
	let applyUs: number | undefined;
	function beforeInput() {
		const at = performance.now();
		const painted =
			workload === 'manuscript'
				? manuscriptFrames(at)
				: frame()
						.then(frame)
						.then(() => elapsed(at));
		input = {
			at,
			focused: document.hasFocus(),
			visible: document.visibilityState === 'visible',
			painted,
		};
	}
	async function append() {
		caret(view, index, workload);
		view.addEventListener('beforeinput', beforeInput, { once: true, capture: true });
		try {
			check(document.execCommand('insertText', false, index === 0 ? ' extra' : ' again'));
			check(!!input);
			await accepted.promise;
		} finally {
			view.removeEventListener('beforeinput', beforeInput, true);
		}
	}
	function record() {
		check(!!callback && recording === undefined);
		recording = performance.now();
		callback();
	}
	function hold(flush: () => void) {
		if (input && !callback) {
			acceptUs = elapsed(input.at);
			callback = flush;
			if (index === 0) {
				queueMicrotask(record);
			}
			accepted.resolve();
		}
	}
	function send() {
		check(recording !== undefined && sendUs === undefined);
		sendUs = elapsed(recording);
	}
	function apply() {
		check(recording !== undefined && applyUs === undefined);
		applyUs = elapsed(recording);
		applied.resolve();
	}
	async function result() {
		await applied.promise;
		check(
			!!input &&
				acceptUs !== undefined &&
				sendUs !== undefined &&
				applyUs !== undefined &&
				sendUs <= applyUs,
		);
		const { focused, visible, painted } = input;
		progress?.begin('frame');
		const timing = await painted;
		check(acceptUs <= (typeof timing === 'number' ? timing : timing.firstFrameUs));
		return {
			acceptUs,
			...(typeof timing === 'number' ? { secondFrameUs: timing } : timing),
			sendUs,
			applyUs,
			focused,
			visible,
			caret: caret(view, index + 1, workload),
		};
	}
	return { append, record, hold, send, apply, result };
}

export async function measuredWorkspace(
	target: HTMLElement,
	output: HTMLElement,
	session: string,
	port: WorkspacePort,
	trial: Trial,
	progress?: Progress,
	workload: Workload = 'small',
) {
	const base = initialTotal(workload);
	const deadline = performance.now() + 75_000;
	const ready = Promise.withResolvers<HTMLElement>();
	const closed = Promise.withResolvers<void>();
	const mounted = new Set<Element>();
	const observer = new MutationObserver(() => {
		for (const chapter of target.querySelectorAll<HTMLElement>(selector)) {
			mounted.add(chapter);
			ready.resolve(chapter);
		}
		if (target.querySelector('[role="status"]')?.textContent === 'Fixture closed') {
			closed.resolve();
		}
	});
	observer.observe(target, { subtree: true, childList: true, characterData: true });
	let focusChanges = 0;
	let visibilityChanges = 0;
	const events = new AbortController();
	const options = { signal: events.signal };
	const focus = () => {
		focusChanges++;
	};
	window.addEventListener('focus', focus, options);
	window.addEventListener('blur', focus, options);
	document.addEventListener(
		'visibilitychange',
		() => {
			visibilityChanges++;
		},
		options,
	);
	let current: ReturnType<typeof gesture> | undefined;
	const measurement = editorTrial(trial, () => current?.apply(), workload);
	function fail(error: unknown) {
		workspace.display?.stop(error);
	}
	function writer(message: string) {
		if (JSON.parse(message).op === 'record') {
			check(!!current);
			current.send();
		}
		return port.writer(message);
	}
	const workspace = mountWorkspace(
		target,
		session,
		writer,
		port.upload,
		{
			send: port.display(fail),
			measurement,
			render({ live, recorded }) {
				output.textContent =
					live === undefined && recorded === undefined ? '' : `${live ?? '-'}/${recorded ?? '-'}`;
			},
		},
		(flush) => {
			current?.hold(flush);
			return true;
		},
	);
	const display = workspace.display;
	check(!!display);
	async function script() {
		const view = await ready.promise;
		const text = view.querySelector('p')?.firstChild;
		check(text instanceof Text && text.data === texts[0]);
		view.focus();
		document.getSelection()?.collapse(text, text.length);
		const enroll = port.enroll(fail);
		const message = raw({ op: 'enroll', session });
		ack(
			await wait(performance.now() + 2000, () =>
				enroll(message, async (notice) => {
					await workspace.capture(notice);
				}),
			),
		);
		await display!.bind();
		progress?.begin('start');
		await measurement.start;
		progress?.begin('frame');
		await frame();
		const gestures = [];
		for (let index = 0; index < (trial === 'cancel' ? 1 : 2); index++) {
			if (index === 1 && workload === 'manuscript') {
				await frame();
			}
			progress?.begin('accept');
			current = gesture(view, index, workload, progress);
			await current.append();
			if (index === 1) {
				progress?.begin('checkpoint', 5);
				await measurement.through(5);
				check(trial === 'idle' || output.textContent === `${base + 2}/${base + 1}`);
			}
			progress?.begin('apply');
			if (index === 1) {
				current.record();
			}
			const result = await current.result();
			gestures.push(result);
			const pass = index === 0 ? 4 : 6;
			progress?.begin('checkpoint', pass);
			await measurement.through(pass);
			await tick();
			const total = base + 1 + index;
			check(trial !== 'active' || output.textContent === `${total}/${total}`);
			check(
				workspace.loads() === 1 && mounted.size === 1 && target.querySelector(selector) === view,
			);
		}
		progress?.begin('drained');
		await measurement.drained;
		check(focusChanges <= 65535 && visibilityChanges <= 65535);
		return { gestures, ...measurement.metrics(), focusChanges, visibilityChanges };
	}
	try {
		const metrics = await scenario(deadline, script, display.signal);
		progress?.begin('close');
		click(target, 'Close Project');
		try {
			await wait(Math.min(deadline, performance.now() + 30_000), () => closed.promise);
			check(display.signal.aborted && !output.textContent);
		} catch {
			throw new Failure('cleanup');
		}
		return metrics;
	} catch (error) {
		progress?.fail();
		throw error;
	} finally {
		events.abort();
		observer.disconnect();
		display.stop();
		await workspace.destroy();
	}
}
