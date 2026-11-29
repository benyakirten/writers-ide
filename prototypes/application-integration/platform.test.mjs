import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdtemp, mkdir, writeFile, readFile, rm, chmod, symlink } from 'node:fs/promises';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { tmpdir } from 'node:os';
import path from 'node:path';
import {
	EnvironmentUnavailable,
	platformPlan,
	nativeParentPath,
	findTool,
	pnpmInvocation,
	selectDeb,
	copyLauncher,
	parseEnvironmentProbe,
	requireAvailableEnvironment,
} from './platform.mjs';

test('native parent arguments use Rust-compatible Windows paths without changing Node cleanup paths', () => {
	for (const [parent, expected] of [
		['D:\\fixture with spaces\\scratch', '\\\\?\\D:\\fixture with spaces\\scratch'],
		['\\\\server\\share\\scratch', '\\\\?\\UNC\\server\\share\\scratch'],
		['\\\\?\\D:\\fixture\\scratch', '\\\\?\\D:\\fixture\\scratch'],
	]) {
		assert.equal(nativeParentPath(parent, 'win32'), expected);
		assert.equal(nativeParentPath(parent, 'linux'), parent);
		assert.equal(nativeParentPath(parent, 'darwin'), parent);
	}
});

test('fixture config explicitly selects an existing Windows ICO instead of the missing default', async () => {
	const configUrl = new URL('./src-tauri/tauri.conf.json', import.meta.url);
	const config = JSON.parse(await readFile(configUrl, 'utf8'));
	const icon = config.bundle.icon.find((icon) => icon.endsWith('.ico'));
	assert.ok(icon, 'bundle.icon must include a Windows ICO path');
	const bytes = await readFile(new URL(icon, configUrl));
	assert.deepEqual([...bytes.subarray(0, 4)], [0, 0, 1, 0]);
	assert.ok(bytes.readUInt16LE(4) > 0, 'ICO must contain at least one image');
});

test('artifact plans select app, embedded-asset exe and extracted deb without installer execution', () => {
	const mac = platformPlan('darwin', '/fixture with spaces/target', '/reports/artifacts');
	assert.ok(mac.executable.endsWith('.app/Contents/MacOS/application-integration-fixture'));
	assert.ok(mac.buildArgs.includes('app'));
	const windows = platformPlan(
		'win32',
		'C:\\fixture with spaces\\target',
		'C:\\reports\\artifacts',
	);
	assert.equal(
		windows.executable,
		'C:\\fixture with spaces\\target\\debug\\application-integration-fixture.exe',
	);
	assert.ok(windows.seed.endsWith('seed.exe'));
	assert.ok(windows.launcher.endsWith('process_launcher.exe'));
	assert.ok(windows.buildArgs.includes('--no-bundle'));
	assert.ok(!windows.buildArgs.includes('--bundles'));
	const linux = platformPlan('linux', '/fixture with spaces/target', '/reports/artifacts');
	assert.equal(linux.appDir, '/reports/artifacts/AppDir');
	assert.equal(
		linux.executable,
		'/reports/artifacts/AppDir/usr/bin/application-integration-fixture',
	);
	assert.equal(linux.bundleDirectory, '/fixture with spaces/target/debug/bundle/deb');
	assert.ok(linux.buildArgs.includes('deb'));
	assert.throws(() => platformPlan('freebsd', '/target', '/reports'), EnvironmentUnavailable);
});

test('supervisor snapshot survives rebuilds of the original launcher without changing its hash', async () => {
	const directory = await mkdtemp(path.join(tmpdir(), 'fixture supervisor snapshot-'));
	try {
		const source = path.join(directory, 'target', 'process_launcher.exe');
		const artifacts = path.join(directory, 'artifacts');
		await mkdir(path.dirname(source));
		await mkdir(artifacts);
		await writeFile(source, 'original launcher');
		const snapshot = await copyLauncher(source, artifacts);
		await writeFile(source, 'cargo rebuilt launcher');
		assert.equal(await readFile(snapshot.executable, 'utf8'), 'original launcher');
		assert.equal(
			snapshot.sha256,
			createHash('sha256')
				.update(await readFile(snapshot.executable))
				.digest('hex'),
		);
		assert.equal(snapshot.executable, path.join(artifacts, 'supervisor', 'process_launcher.exe'));
		await assert.rejects(copyLauncher(source, artifacts), { code: 'EEXIST' });
		assert.equal(await readFile(snapshot.executable, 'utf8'), 'original launcher');
	} finally {
		await rm(directory, { recursive: true, force: true });
	}
});

test('only valid, explicit probe results can classify an environment as unavailable', () => {
	for (const platform of ['linux', 'win32']) {
		const available = { available: true, reason: null, details: { runtime: 'observed' } };
		assert.deepEqual(
			requireAvailableEnvironment(parseEnvironmentProbe(JSON.stringify(available), platform)),
			available,
		);
		for (const reason of [
			'desktop-unavailable',
			platform === 'linux' ? 'webkit-unavailable' : 'webview2-unavailable',
		]) {
			const value = parseEnvironmentProbe(
				JSON.stringify({ available: false, reason, details: {} }),
				platform,
			);
			assert.throws(() => requireAvailableEnvironment(value), EnvironmentUnavailable);
		}
		for (const output of [
			'not JSON',
			'{}',
			'null',
			JSON.stringify({ available: false, reason: 'timeout', details: {} }),
			JSON.stringify({ available: true, reason: 'desktop-unavailable', details: {} }),
			JSON.stringify({ available: false, reason: 'desktop-unavailable', details: [] }),
		]) {
			assert.throws(
				() => parseEnvironmentProbe(output, platform),
				(error) => error instanceof Error && !(error instanceof EnvironmentUnavailable),
			);
		}
	}
});

test('pnpm JavaScript entry is explicit, absolute and invoked by Node with literal arguments', async () => {
	const directory = await mkdtemp(path.join(tmpdir(), 'fixture tools with spaces-'));
	try {
		const cli = path.join(directory, 'pnpm.cjs');
		await writeFile(cli, '');
		for (const platform of ['win32', 'darwin', 'linux']) {
			assert.deepEqual(await pnpmInvocation({ platform, env: { WIDE_FIXTURE_PNPM_CLI: cli } }), {
				command: process.execPath,
				prefix: [cli],
				cli,
			});
		}
		for (const cli of [
			'pnpm.cjs',
			path.join(directory, 'pnpm.cmd'),
			path.join(directory, 'missing.cjs'),
		]) {
			await assert.rejects(
				pnpmInvocation({ platform: 'win32', env: { WIDE_FIXTURE_PNPM_CLI: cli } }),
				EnvironmentUnavailable,
			);
		}
		await assert.rejects(pnpmInvocation({ platform: 'win32', env: {} }), /WIDE_FIXTURE_PNPM_CLI/);
		await assert.rejects(findTool('pnpm.cmd', { platform: 'win32', env: {} }), /command shim/);
		await assert.rejects(findTool('pnpm.bat', { platform: 'win32', env: {} }), /command shim/);
	} finally {
		await rm(directory, { recursive: true, force: true });
	}
});

test(
	'tool lookup resolves executable files on PATH without shell interpretation',
	{ skip: process.platform === 'win32' },
	async () => {
		const directory = await mkdtemp(path.join(tmpdir(), 'fixture tools with spaces-'));
		try {
			const executable = path.join(directory, 'tool & literal');
			await writeFile(executable, '#!/bin/sh\nexit 0\n');
			await chmod(executable, 0o755);
			assert.equal(
				await findTool('tool & literal', { platform: 'linux', env: { PATH: directory } }),
				executable,
			);
			await assert.rejects(
				findTool('missing', { env: { PATH: directory } }),
				EnvironmentUnavailable,
			);
		} finally {
			await rm(directory, { recursive: true, force: true });
		}
	},
);

test(
	'tool lookup preserves multicall proxy names while validating symlink targets',
	{ skip: process.platform === 'win32' },
	async (t) => {
		const directory = await mkdtemp(path.join(tmpdir(), 'fixture multicall tools-'));
		t.after(() => rm(directory, { recursive: true, force: true }));
		const proxy = path.join(directory, 'rustup');
		await writeFile(
			proxy,
			'#!/bin/sh\ncase "$0" in\n  */cargo) printf \'%s\\n\' "$@" ;;\n  *) exit 64 ;;\nesac\n',
			{ mode: 0o755 },
		);
		const cargo = path.join(directory, 'cargo');
		await symlink('rustup', cargo);
		const command = await findTool('cargo', { platform: 'linux', env: { PATH: directory } });
		assert.equal(command, cargo);
		assert.equal(
			execFileSync(command, ['build', '--locked'], { encoding: 'utf8', timeout: 5_000 }),
			'build\n--locked\n',
		);
		await symlink('missing', path.join(directory, 'rustc'));
		await assert.rejects(
			findTool('rustc', { platform: 'linux', env: { PATH: directory } }),
			EnvironmentUnavailable,
		);
	},
);

test('Debian artifact discovery requires exactly one regular deb and never guesses a version', async () => {
	const directory = await mkdtemp(path.join(tmpdir(), 'fixture deb artifacts-'));
	try {
		await assert.rejects(selectDeb(directory), /found 0/);
		const artifact = path.join(directory, 'fixture arbitrary version.deb');
		await writeFile(artifact, '');
		assert.equal(await selectDeb(directory), artifact);
		await writeFile(path.join(directory, 'another.deb'), '');
		await assert.rejects(selectDeb(directory), /found 2/);
		await rm(artifact);
		await rm(path.join(directory, 'another.deb'));
		await mkdir(artifact);
		await assert.rejects(selectDeb(directory), /not a regular file/);
	} finally {
		await rm(directory, { recursive: true, force: true });
	}
});
