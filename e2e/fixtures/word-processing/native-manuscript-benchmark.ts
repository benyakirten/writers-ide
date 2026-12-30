import { invoke } from '@tauri-apps/api/core';
import { check, nativeManuscriptReader, until } from './native-manuscript-reader';

type Strategy = 'contiguous' | 'windowed';
type Report = { loaded: number[]; current: number; selected: string; undo: number; redo: number };
type FixtureControls = {
	editBenchmarkParagraph(number: number, prefix: string): void;
	replayBenchmarkEdit(direction: 'undo' | 'redo'): boolean;
};

type Body = { content: { type: string; content?: { text: string }[] }[] };

const sourceEdit = 'Source draft. ';
const destinationEdit = 'Destination draft. ';
const numbers = (first: number, last: number) =>
	Array.from({ length: last - first + 1 }, (_, index) => first + index);

function report(): Report | undefined {
	const json = document.querySelector('[data-testid="sparse-manuscript-report"]')?.textContent;
	return json ? (JSON.parse(json) as Report) : undefined;
}

function chapter(number: number): HTMLButtonElement {
	const buttons = document.querySelectorAll<HTMLButtonElement>(
		'nav[aria-label="Chapter destinations"] button',
	);
	const button = buttons[number - 1];
	check(button?.textContent?.trim() === `Chapter ${number}`, `Missing chapter button ${number}.`);
	return button;
}

function active(number: number): boolean {
	const button = chapter(number);
	return !button.disabled && button.getAttribute('aria-current') === 'true';
}

function edited(number: number, prefix: string): boolean {
	const paragraphs = document.querySelectorAll('[aria-label="Sparse manuscript"] p');
	const marker = `${prefix}Chapter ${number} paragraph 1:`;
	return Array.from(paragraphs).some((paragraph) => paragraph.textContent?.startsWith(marker));
}

function expectedSelection(bodies: Map<number, string>): string {
	const text: string[] = [];
	for (const number of numbers(1, 32)) {
		const json = bodies.get(number);
		check(json, `Missing selected chapter body ${number}.`);
		const body = JSON.parse(json) as Body;
		const blocks = body.content.filter((block) => block.content);
		for (const [index, block] of blocks.entries()) {
			const prefix =
				index === 1 && number === 1
					? sourceEdit
					: index === 1 && number === 32
						? destinationEdit
						: '';
			text.push(prefix + block.content!.map(({ text }) => text).join(''));
		}
	}
	return text.join('\n');
}

export function createNativeManuscriptBenchmark(strategy: Strategy) {
	const { read, reads, bodies, summarize } = nativeManuscriptReader();

	async function navigate(label: string, number: number, expectedReads: number[], extend = false) {
		const button = chapter(number);
		button.scrollIntoView({ block: 'nearest' });
		const offset = reads.length;
		const started = performance.now();
		button.dispatchEvent(new MouseEvent('click', { bubbles: true, shiftKey: extend }));
		await until(() => active(number), label);
		const elapsedMs = performance.now() - started;
		return summarize(label, elapsedMs, offset, expectedReads);
	}

	function verifyEdit(
		controls: FixtureControls,
		direction: 'undo' | 'redo',
		number: number,
		prefix: string,
	): void {
		check(
			controls.replayBenchmarkEdit(direction),
			`Could not ${direction} the Chapter ${number} edit.`,
		);
		check(
			edited(number, prefix) === (direction === 'redo'),
			`${direction} did not restore the expected Chapter ${number} text.`,
		);
	}

	async function run(controls: FixtureControls) {
		try {
			await until(() => active(1), 'Chapter 1');
			await document.fonts.ready;
			check(reads.length === 1 && reads[0].number === 1, 'Startup must only read Chapter 1.');
			controls.editBenchmarkParagraph(1, sourceEdit);
			check(edited(1, sourceEdit), 'Source edit did not reach the editor.');
			const windowed = strategy === 'windowed';
			const jumpReads = windowed ? [2, 31, 32, 33] : numbers(2, 32);
			const jump = await navigate('Chapter 1 → 32', 32, jumpReads);
			const mountedAfterJump = report()?.loaded;
			check(
				mountedAfterJump?.join() === [1, ...jumpReads].join(),
				'Unexpected mounted chapters after the jump.',
			);
			controls.editBenchmarkParagraph(32, destinationEdit);
			check(edited(32, destinationEdit), 'Destination edit did not reach the editor.');
			const revisit = await navigate('Visit Chapter 16', 16, windowed ? [15, 16, 17] : []);
			verifyEdit(controls, 'undo', 32, destinationEdit);
			verifyEdit(controls, 'undo', 1, sourceEdit);
			verifyEdit(controls, 'redo', 1, sourceEdit);
			verifyEdit(controls, 'redo', 32, destinationEdit);
			await navigate('Return to Chapter 1', 1, []);
			const missing = windowed ? [...numbers(3, 14), ...numbers(18, 30)] : [];
			const selection = await navigate('Select Chapters 1–32', 32, missing, true);
			check(
				report()?.selected === expectedSelection(bodies),
				'The cross-chapter selection did not match the full text.',
			);
			verifyEdit(controls, 'undo', 32, destinationEdit);
			verifyEdit(controls, 'redo', 32, destinationEdit);
			await invoke('manuscript_benchmark_finish', {
				report: {
					strategy,
					userAgent: navigator.userAgent,
					phases: [jump, revisit, selection],
					mountedAfterJump,
					reads,
				},
			});
		} catch (error) {
			const detail = error instanceof Error ? error.message : String(error);
			await invoke('manuscript_benchmark_finish', { report: { strategy, error: detail } });
		}
	}

	Reflect.set(window, 'readSparseManuscriptChapter', read);
	return run;
}
