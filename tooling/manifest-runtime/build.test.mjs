import assert from 'node:assert/strict';
import { access, cp, mkdir, mkdtemp, rm, symlink } from 'node:fs/promises';
import { execFileSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';

const repository = fileURLToPath(new URL('../../', import.meta.url));

test(
	'standalone browser fixture builds from clean source and generates its locale dependency',
	{ timeout: 300_000 },
	async (t) => {
		const root = await mkdtemp(path.join(tmpdir(), 'manifest-runtime-clean-'));
		t.after(() => rm(root, { recursive: true, force: true }));
		for (const relative of [
			'src/lib',
			'packages-js',
			'src-tauri/src/plugin_integrity',
			'src-tauri/src/plugin_manifest',
			'tooling/manifest-runtime',
			'e2e/fixtures/manifest-runtime',
			'messages',
			'project.inlang/settings.json',
			'package.json',
		]) {
			const destination = path.join(root, relative);
			await mkdir(path.dirname(destination), { recursive: true });
			await cp(path.join(repository, relative), destination, {
				recursive: true,
				filter(source) {
					const parts = path.relative(repository, source).split(path.sep);
					return !parts.some((part) =>
						['node_modules', 'target', 'generated', 'dist', 'paraglide'].includes(part),
					);
				},
			});
		}
		await symlink(
			path.join(repository, 'node_modules'),
			path.join(root, 'node_modules'),
			process.platform === 'win32' ? 'junction' : 'dir',
		);
		const runtime = path.join(root, 'src/lib/paraglide/runtime.js');
		await assert.rejects(access(runtime), { code: 'ENOENT' });
		await assert.rejects(access(path.join(root, '.svelte-kit')), { code: 'ENOENT' });
		const output = path.join(root, 'dist');
		execFileSync(
			process.execPath,
			[
				path.join(repository, 'node_modules/vite/bin/vite.js'),
				'build',
				'--config',
				path.join(root, 'e2e/fixtures/manifest-runtime/vite.config.ts'),
				'--outDir',
				output,
			],
			{ cwd: root, timeout: 260_000, maxBuffer: 1_048_576 },
		);
		await access(runtime);
		await access(path.join(output, 'index.html'));
		await access(path.join(root, 'tooling/manifest-runtime/generated/catalog.json'));
	},
);
