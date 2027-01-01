import type { content } from '../capture/adapter';
import { check, Failure, type Mode } from '../capture/wire';
import { cancellation, Interrupted } from './cancellation';
import { elapsed, passSequence, type Trial } from './trial';

type Snapshot = Awaited<ReturnType<ReturnType<typeof content>>>;
type Row = { pass: number; mode: Mode; reads: number; disposeUs: number; receiptUs: number | null };

export function consumerTrial(trial: Trial) {
	const interrupt = trial === 'cancel' ? cancellation() : undefined;
	const passes: Row[] = [];
	const done = Promise.withResolvers<void>();
	const sequence = passSequence();
	const limit = trial === 'active' ? 8 : trial === 'cancel' ? 2 : 0;
	let hinted = false;
	let started = 0;
	let reading = false;
	let finished = false;
	function hint(modes: Mode[]) {
		check(!finished && trial !== 'idle' && (!hinted || trial === 'active'));
		if (!hinted) {
			check(modes.length === 2);
			hinted = true;
		}
	}
	function cancel(ordinal: number) {
		check(!!interrupt && started === 2 && !finished);
		interrupt.cancel(ordinal);
	}
	function begin(mode: Mode) {
		const start = performance.now();
		check(!reading && started < limit);
		reading = true;
		started++;
		const pass = started;
		const expected = sequence.next(mode);
		let reads = 0;
		let interrupted = false;
		function observe(handle: Snapshot) {
			return {
				...handle,
				async readChapter(id: string, signal?: AbortSignal) {
					const index = pass <= 2 ? reads : 41;
					check(handle.chapters[index]?.id === id);
					let body;
					try {
						body = await handle.readChapter(id, signal);
					} catch (error) {
						interrupted = error instanceof Interrupted;
						throw error;
					}
					const text =
						index === 41 && expected !== 200
							? expected === 201
								? 'Chapter 42 extra'
								: 'Chapter 42 extra again'
							: `Chapter ${index + 1}`;
					const block = body[0];
					check(body.length === 1 && block.kind === 'paragraph' && block.runs.length === 1);
					const run = block.runs[0];
					check(run.text === text && !run.bold && !run.italic);
					reads++;
					return body;
				},
				async dispose() {
					try {
						await handle.dispose();
					} catch (error) {
						// Native abandonment verifies slot removal after a failed read.
						if (
							!interrupted ||
							interrupt?.timings().rejectUs == null ||
							!(error instanceof Failure && error.message === 'invalid-input')
						) {
							throw new Failure('cleanup');
						}
					}
					passes.push({ pass, mode, reads, disposeUs: elapsed(start), receiptUs: null });
				},
			};
		}
		function validate(total: number) {
			sequence.accept(mode, total, reads);
		}
		function finish(abandoned = false) {
			const row = passes[pass - 1];
			check(!!row && interrupted === abandoned);
			if (!abandoned) {
				row.receiptUs = elapsed(start);
				check(row.receiptUs >= row.disposeUs);
			}
			reading = false;
		}
		return { observe, validate, finish };
	}
	function drained() {
		if (trial === 'active' ? sequence.complete() : started === limit) {
			finished = true;
			done.resolve();
		}
	}
	async function result() {
		if (limit) {
			await done.promise;
		}
		const timings = interrupt?.timings() ?? { abortUs: null, rejectUs: null };
		return { passes, ...timings };
	}
	return { trial, observer: interrupt?.observer, hint, cancel, begin, drained, result };
}
