import { lstat, mkdir, mkdtemp, readdir, rename, rmdir, unlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const root = new URL('../../', import.meta.url);
const executable = fileURLToPath(
	new URL(
		'./src-tauri/target/debug/bundle/macos/Native Services Fixture.app/Contents/MacOS/native-services-fixture',
		import.meta.url,
	),
);
const watchdogMs = 75_000 + 30_000;

async function observe(child, reader, evidence, stop) {
	let broken = false;
	let exited = false;
	child.stdout.on('data', reader.push);
	child.stdout.on('error', () => {
		broken = true;
	});
	child.on('error', () => {
		broken = true;
	});
	child.once('exit', (code) => {
		exited = true;
		stop?.();
		evidence.exitCode = code;
	});
	const timeout = setTimeout(() => {
		evidence.timedOut = true;
		if (!exited) {
			child.kill('SIGKILL');
		}
		// A descendant might still hold the pipe after the native process exits.
		child.stdout.destroy();
	}, watchdogMs);
	try {
		await new Promise((resolve) => child.once('close', resolve));
		if (!broken && !evidence.timedOut) {
			return reader.finish(child.stdout.readableEnded);
		}
	} finally {
		clearTimeout(timeout);
		stop?.();
	}
}

async function cleanup(parent, original) {
	const current = await lstat(parent);
	if (!current.isDirectory() || current.dev !== original.dev || current.ino !== original.ino) {
		return null;
	}
	const entries = await readdir(parent);
	if (entries.length !== 0) {
		return false;
	}
	// Never recursively remove leftovers, even after a watchdog failure.
	await rmdir(parent);
	return true;
}

export async function supervise(flag, launch, reader, evidence, measure) {
	let parent;
	let original;
	try {
		parent = await mkdtemp(join(tmpdir(), 'wide-count-'));
		original = await lstat(parent);
		const start = measure?.clock();
		const child = launch(executable, [flag], {
			cwd: root,
			stdio: ['ignore', 'pipe', 'ignore'],
			env: { ...process.env, TMPDIR: parent, TMP: parent, TEMP: parent },
		});
		const stop = measure?.monitor(child);
		if (measure) {
			child.once('exit', () => {
				evidence.elapsedUs = Math.round((measure.clock() - start) * 1000);
			});
		}
		return await observe(child, reader, evidence, stop);
	} catch {
		// Keep unavailable evidence null. Never forward process or filesystem errors.
		evidence.exitCode = null;
	} finally {
		if (original) {
			evidence.emptyParent = await cleanup(parent, original).catch(() => null);
		}
	}
}

export async function resultsDirectory() {
	const directory = new URL('performance-results/', root);
	await mkdir(directory, { recursive: true });
	const info = await lstat(directory);
	if (!info.isDirectory()) {
		throw new Error('Invalid results directory');
	}
	return directory;
}

export async function saveResult(directory, name, result) {
	const output = new URL(name, directory);
	const temporary = new URL(`.word-count-${process.pid}.tmp`, directory);
	await writeFile(temporary, JSON.stringify(result, null, 2) + '\n', { flag: 'wx', mode: 0o600 });
	try {
		await rename(temporary, output);
	} catch (error) {
		await unlink(temporary);
		throw error;
	}
}
