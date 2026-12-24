import assert from 'node:assert/strict';
import { fork } from 'node:child_process';
import { once } from 'node:events';
import { fileURLToPath } from 'node:url';
import { openSelectiveHistory } from './selective-store.mjs';

const writerScript = fileURLToPath(new URL('./incremental-writer.mjs', import.meta.url));

export async function pausedSave(path, mode, request, onStaged) {
	const writer = fork(writerScript, [path, mode], { execArgv: [] });
	const closed = new Promise((resolve) => writer.once('close', (code) => resolve(code)));
	const signal = AbortSignal.timeout(5000);
	function stopWriter() {
		writer.kill();
	}
	signal.addEventListener('abort', stopWriter, { once: true });
	let finished = false;
	try {
		const staged = once(writer, 'message', { signal });
		writer.send(request);
		const [notice] = await staged;
		assert.equal(notice.kind, 'staged', notice.reason);
		const decision = onStaged();
		const outcome = once(writer, 'message', { signal });
		writer.send({ kind: decision });
		const [result] = await outcome;
		assert.equal(await closed, 0);
		finished = true;
		return result;
	} finally {
		signal.removeEventListener('abort', stopWriter);
		if (!finished) {
			stopWriter();
			await closed;
		}
	}
}

export function withReader(path, read) {
	const reader = openSelectiveHistory(path);
	try {
		return read(reader);
	} finally {
		reader.close();
	}
}

export function appendParagraph(chapter, text) {
	const paragraph = { type: 'paragraph', content: [{ type: 'text', text }] };
	const blocks = [...chapter.content, paragraph];
	return { ...chapter, content: blocks };
}
