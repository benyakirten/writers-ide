import { invoke } from '@tauri-apps/api/core';

type ChapterRead = { document: string; nativeReadMs: number };

export function check(condition: unknown, error: string): asserts condition {
	if (!condition) {
		throw new Error(error);
	}
}

export function until(predicate: () => boolean, description: string): Promise<void> {
	return new Promise((resolve, reject) => {
		const observer = new MutationObserver(evaluate);
		const timeout = window.setTimeout(() => {
			observer.disconnect();
			reject(new Error(`Timed out waiting for ${description}.`));
		}, 5000);
		function evaluate(): void {
			try {
				const failure = document.querySelector('[role="alert"]')?.textContent?.trim();
				check(!failure, failure ?? 'Could not load the benchmark chapter.');
				if (predicate()) {
					observer.disconnect();
					clearTimeout(timeout);
					resolve();
				}
			} catch (error) {
				observer.disconnect();
				clearTimeout(timeout);
				reject(error);
			}
		}
		observer.observe(document.body, {
			subtree: true,
			childList: true,
			characterData: true,
			attributes: true,
		});
		evaluate();
	});
}

export function nativeManuscriptReader() {
	const reads: { number: number; bytes: number; nativeReadMs: number; invokeMs: number }[] = [];
	const bodies = new Map<number, string>();
	const encoder = new TextEncoder();

	async function read(number: number): Promise<string> {
		const start = performance.now();
		const { document, nativeReadMs } = await invoke<ChapterRead>('manuscript_benchmark_chapter', {
			number,
		});
		const invokeMs = performance.now() - start;
		reads.push({ number, bytes: encoder.encode(document).length, nativeReadMs, invokeMs });
		bodies.set(number, document);
		return document;
	}

	function summarize(label: string, elapsedMs: number, offset: number, expectedReads: number[]) {
		const samples = reads.slice(offset);
		check(
			samples.map((sample) => sample.number).join() === expectedReads.join(),
			`${label} read unexpected bodies.`,
		);
		return {
			label,
			elapsedMs,
			reads: samples.length,
			bodyBytes: samples.reduce((sum, sample) => sum + sample.bytes, 0),
			nativeReadMs: samples.reduce((sum, sample) => sum + sample.nativeReadMs, 0),
			invokeMs: samples.reduce((sum, sample) => sum + sample.invokeMs, 0),
		};
	}

	return { read, reads, bodies, summarize };
}
