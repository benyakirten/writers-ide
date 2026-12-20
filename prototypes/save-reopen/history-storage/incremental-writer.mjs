import { once } from 'node:events';
import { appendGroupedAction } from './grouped-store.mjs';
import { appendChapterVersion } from './incremental-store.mjs';

const [path, mode] = process.argv.slice(2);
if (!path || !process.send || (mode !== 'single' && mode !== 'grouped')) {
	throw new Error('The incremental-save runner must start this writer with IPC and a fixture path');
}

const rollback = new Error('Injected pre-commit failure');

async function pauseBeforeCommit() {
	const decision = once(process, 'message', { signal: AbortSignal.timeout(5000) });
	process.send({ kind: 'staged' });
	const [{ kind }] = await decision;
	if (kind === 'rollback') {
		throw rollback;
	}
	if (kind !== 'commit') {
		throw new Error('Expected a commit or rollback decision');
	}
}

async function run(request) {
	let message;
	try {
		const append = mode === 'grouped' ? appendGroupedAction : appendChapterVersion;
		const receipt = await append(path, request, pauseBeforeCommit);
		message = { kind: 'committed', receipt };
	} catch (error) {
		message = { kind: error === rollback ? 'rolled-back' : 'failed', reason: String(error) };
	}
	if (!process.connected) {
		return;
	}
	process.send(message, (error) => {
		if (error) {
			console.error(error);
			process.exitCode = 1;
		}
		if (process.connected) {
			process.disconnect();
		}
	});
}

process.once('message', run);
