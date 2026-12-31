import type { blocks } from '../capture/decode';
import { active, type Mode } from '../capture/wire';

type Body = ReturnType<typeof blocks>;
type Entry = { version: string; count: number };
interface Snapshot {
	readonly freshness: Mode;
	readonly chapters: readonly { id: string; contentVersion: string }[];
	readChapter(id: string, signal?: AbortSignal): Promise<Body>;
	dispose(): Promise<void>;
}

const whitespace = /\p{White_Space}/u;
const yieldTask = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

export async function countWords(body: Body, signal?: AbortSignal, pause = yieldTask) {
	let total = 0;
	const slice = 16384;
	let remaining = slice;
	active(Infinity, signal);
	for (const block of body) {
		// Empty blocks and page breaks also consume work even though they contain no text.
		remaining--;
		if (remaining === 0) {
			await pause();
			active(Infinity, signal);
			remaining = slice;
		}
		if (block.kind === 'pageBreak') {
			continue;
		}
		let inside = false;
		for (const run of block.runs) {
			for (const character of run.text) {
				const word = !whitespace.test(character);
				if (word && !inside) {
					total++;
				}
				inside = word;
				remaining--;
				if (remaining === 0) {
					await pause();
					active(Infinity, signal);
					remaining = slice;
				}
			}
		}
	}
	return total;
}

// One instance per activation and opening. The caller serializes passes and owns refresh scheduling.
export function createCounter(pause = yieldTask) {
	const caches = { live: new Map<string, Entry>(), recorded: new Map<string, Entry>() };
	return async function count(snapshot: Snapshot, signal?: AbortSignal) {
		const previous = caches[snapshot.freshness];
		const next = new Map<string, Entry>();
		let total = 0;
		try {
			for (const { id, contentVersion } of snapshot.chapters) {
				active(Infinity, signal);
				let entry = previous.get(id);
				if (entry?.version !== contentVersion) {
					const body = await snapshot.readChapter(id, signal);
					const count = await countWords(body, signal, pause);
					entry = { version: contentVersion, count };
					await pause();
				}
				next.set(id, entry);
				total += entry.count;
			}
		} finally {
			await snapshot.dispose();
		}
		active(Infinity, signal);
		caches[snapshot.freshness] = next;
		return total;
	};
}
