import { expect, it, vi } from 'vitest';
import { blocks } from '../capture/decode';
import { encoder, type Mode } from '../capture/wire';
import { checkpoints, rules } from './cases.json';
import { countWords, createCounter } from './count';

const immediate = () => Promise.resolve();

function decode(parts: (string[] | null)[]) {
	const result = parts.map((texts, index) => {
		if (!texts) {
			return { kind: 'pageBreak' };
		}
		const runs = texts.map((text, i) => ({ text, bold: i % 2 === 1, italic: false }));
		return index === 0 ? { kind: 'heading', level: 2, runs } : { kind: 'paragraph', runs };
	});
	const bytes = encoder.encode(JSON.stringify({ v: 1, result }));
	return blocks(bytes.buffer);
}

it.each(rules)('$name', async ({ blocks, total }) => {
	expect(await countWords(decode(blocks))).toBe(total);
});

type Manuscript = Map<string, string[]>;
function snapshot(manuscript: Manuscript, freshness: Mode) {
	const chapters = Array.from(manuscript, ([id, body]) => ({
		id,
		title: `Chapter ${id}`,
		contentVersion: JSON.stringify(body),
	}));
	const readChapter = vi.fn(async (id: string) => {
		const body = manuscript.get(id)!;
		return decode(body.map((text) => [text]));
	});
	return { chapters, freshness, readChapter, dispose: vi.fn(immediate) };
}

it('counts a complete outline in each mode, reading only changed survivors', async () => {
	const count = createCounter(immediate);
	const steps = checkpoints.values();
	async function verify(name: string, live: Manuscript, recorded = live) {
		const step = steps.next().value!;
		expect(step.name).toBe(name);
		for (const mode of ['live', 'recorded'] as const) {
			const handle = snapshot(mode === 'live' ? live : recorded, mode);
			if (name === 'renamed and moved') {
				handle.chapters.reverse();
				handle.chapters[0].title = 'A different title';
			}
			expect(await count(handle)).toBe(step[mode]);
			expect(handle.readChapter).toHaveBeenCalledTimes(step.reads[mode === 'live' ? 0 : 1]);
			if (name === 'merged' || name === 'redo') {
				expect(handle.readChapter.mock.calls[0][0]).toBe('42');
			}
			expect(handle.dispose).toHaveBeenCalledOnce();
		}
	}
	const initial: Manuscript = new Map();
	for (let i = 1; i <= 100; i++) {
		initial.set(String(i), [`Chapter ${i}`]);
	}
	await verify('initial', initial);
	const edited = new Map(initial).set('42', ['Chapter 42 one']);
	await verify('accepted', edited, initial);
	await verify('confirmed', edited);
	const submitted = new Map(edited).set('42', ['Chapter 42 one two']);
	const latest = new Map(submitted).set('42', ['Chapter 42 one two three']);
	await verify('later typing survives confirmation', latest, submitted);
	await verify('caught up', latest);
	await verify('renamed and moved', latest);
	await verify('added', new Map(latest).set('101', ['New chapter']));
	await verify('removed', latest);
	const merged = new Map(latest);
	merged.set('42', [...latest.get('42')!, ...latest.get('43')!]);
	merged.delete('43');
	await verify('merged', merged);
	await verify('undo', latest);
	await verify('redo', merged);
	await verify('visit initial', initial);
	expect(steps.next().done).toBe(true);
});

it('discards a failed pass without changing the last complete cache', async () => {
	const count = createCounter(immediate);
	const original = new Map([['1', ['One']]]);
	await count(snapshot(original, 'live'));
	const changed = new Map([
		['1', ['New words']],
		['2', ['More']],
	]);
	const failed = snapshot(changed, 'live');
	failed.readChapter
		.mockResolvedValueOnce(decode([['New words']]))
		.mockRejectedValueOnce(new Error('unavailable'));
	await expect(count(failed)).rejects.toThrow('unavailable');
	expect(failed.dispose).toHaveBeenCalledOnce();
	const retry = snapshot(original, 'live');
	expect(await count(retry)).toBe(1);
	expect(retry.readChapter).not.toHaveBeenCalled();
});

it('keeps a split word intact at a yield and invalidates formatting-only versions', async () => {
	const count = createCounter(immediate);
	const text = 'a'.repeat(16384) + 'b';
	const source = new Map([['42', [text]]]);
	expect(await count(snapshot(source, 'live'))).toBe(1);
	const formatted = snapshot(source, 'live');
	formatted.chapters[0].contentVersion = 'new marks';
	formatted.readChapter.mockResolvedValueOnce(decode([[text.slice(0, 16384), 'b']]));
	expect(await count(formatted)).toBe(1);
	expect(formatted.readChapter).toHaveBeenCalledOnce();
	const reopened = createCounter(immediate);
	const fresh = snapshot(source, 'live');
	fresh.chapters[0].contentVersion = 'new marks';
	fresh.readChapter.mockResolvedValueOnce(decode([[text.slice(0, 16384), 'b']]));
	expect(await reopened(fresh)).toBe(1);
	expect(fresh.readChapter).toHaveBeenCalledOnce();
});

it('can stop within a long run and releases the snapshot', async () => {
	const stop = new AbortController();
	const pause = vi.fn(async () => stop.abort());
	const count = createCounter(pause);
	const handle = snapshot(new Map([['42', ['a'.repeat(50000)]]]), 'live');
	await expect(count(handle, stop.signal)).rejects.toThrow('cancelled');
	expect(pause).toHaveBeenCalledOnce();
	expect(handle.dispose).toHaveBeenCalledOnce();
});
