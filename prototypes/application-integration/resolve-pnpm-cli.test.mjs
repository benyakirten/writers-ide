import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { resolvePnpmCli } from './resolve-pnpm-cli.mjs';

const execute = promisify(execFile);
const script = fileURLToPath(new URL('./resolve-pnpm-cli.mjs', import.meta.url));

async function installation(t, bin, entry, extra = {}) {
	const dest = await mkdtemp(path.join(tmpdir(), 'pnpm setup with spaces-'));
	t.after(() => rm(dest, { recursive: true, force: true }));
	const directory = path.join(dest, 'node_modules', 'pnpm');
	await mkdir(directory, { recursive: true });
	await writeFile(
		path.join(directory, 'package.json'),
		JSON.stringify({ name: 'pnpm', bin, exports: {}, ...extra }),
	);
	if (entry) {
		const cli = path.join(directory, entry);
		await mkdir(path.dirname(cli), { recursive: true });
		await writeFile(cli, "console.log('installed CLI');\n");
	}
	return { dest, directory };
}

for (const entry of ['bin/pnpm.cjs', 'bin/pnpm.mjs', 'cli/custom.js']) {
	test(`resolves declared JavaScript bin ${entry} despite restrictive exports`, async (t) => {
		const { dest, directory } = await installation(t, { pnpm: entry }, entry);
		assert.equal(await resolvePnpmCli(dest), await realpath(path.join(directory, entry)));
	});
}

test('supports a string bin declaration', async (t) => {
	const { dest, directory } = await installation(t, 'cli/pnpm.cjs', 'cli/pnpm.cjs');
	assert.equal(await resolvePnpmCli(dest), await realpath(path.join(directory, 'cli/pnpm.cjs')));
});

for (const bin of ['pnpm', 'pnpm.exe']) {
	test(`pnpm 12 native bin ${bin} uses the installed Node/Corepack entry`, async (t) => {
		const { dest, directory } = await installation(t, { pnpm: bin }, 'bin/pnpm.mjs', {
			version: '12.4.1',
			type: 'module',
		});
		await writeFile(path.join(directory, bin), 'not JavaScript');
		const cli = await resolvePnpmCli(dest);
		assert.equal(cli, await realpath(path.join(directory, 'bin/pnpm.mjs')));
		const result = await execute(process.execPath, [cli], { timeout: 10_000 });
		assert.equal(result.stdout.trim(), 'installed CLI');
	});
}

test('does not execute or select a command shim when the JavaScript entry is absent', async (t) => {
	const { dest, directory } = await installation(t, { pnpm: 'pnpm.exe' });
	await writeFile(path.join(directory, 'pnpm.cmd'), '@echo shim must not run');
	await assert.rejects(resolvePnpmCli(dest), { code: 'ENOENT' });
});

test('fails for a missing declared JavaScript bin rather than selecting another file', async (t) => {
	const { dest } = await installation(t, { pnpm: 'bin/missing.cjs' }, 'bin/pnpm.mjs');
	await assert.rejects(resolvePnpmCli(dest), { code: 'ENOENT' });
});

test('rejects a directory as the JavaScript entry', async (t) => {
	const { dest, directory } = await installation(t, { pnpm: 'bin/pnpm.mjs' });
	await mkdir(path.join(directory, 'bin/pnpm.mjs'), { recursive: true });
	await assert.rejects(resolvePnpmCli(dest), /not a JavaScript file/);
});

test('rejects missing setup destination and invalid package metadata', async (t) => {
	for (const dest of [undefined, '', 'relative']) {
		await assert.rejects(resolvePnpmCli(dest), /absolute pnpm\/action-setup destination/);
	}
	for (const bin of [undefined, {}, { pnpm: 42 }, '']) {
		const { dest } = await installation(t, bin);
		await assert.rejects(resolvePnpmCli(dest), /no pnpm bin entry/);
	}
});

test('workflow command appends the absolute CLI to GITHUB_ENV', async (t) => {
	const { dest, directory } = await installation(t, { pnpm: 'pnpm.exe' }, 'bin/pnpm.mjs');
	const githubEnv = path.join(dest, 'github env');
	await writeFile(githubEnv, 'EXISTING=value\n');
	await execute(process.execPath, [script], {
		env: { ...process.env, PNPM_SETUP_DEST: dest, GITHUB_ENV: githubEnv },
		timeout: 10_000,
	});
	const cli = await realpath(path.join(directory, 'bin/pnpm.mjs'));
	assert.equal(await readFile(githubEnv, 'utf8'), `EXISTING=value\nWIDE_FIXTURE_PNPM_CLI=${cli}\n`);
});

test('workflow command fails without exporting a nonexistent CLI', async (t) => {
	const { dest } = await installation(t, { pnpm: 'pnpm.exe' });
	const githubEnv = path.join(dest, 'github env');
	await writeFile(githubEnv, 'EXISTING=value\n');
	await assert.rejects(
		execute(process.execPath, [script], {
			env: { ...process.env, PNPM_SETUP_DEST: dest, GITHUB_ENV: githubEnv },
			timeout: 10_000,
		}),
	);
	assert.equal(await readFile(githubEnv, 'utf8'), 'EXISTING=value\n');
});
