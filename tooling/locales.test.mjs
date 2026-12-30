import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { access, cp, mkdir, mkdtemp, readdir, rm, symlink } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const repository = fileURLToPath(new URL('../', import.meta.url));

test(
	'performance typecheck generates real locale modules from clean source',
	{ timeout: 180_000 },
	async (t) => {
		const root = await mkdtemp(path.join(tmpdir(), 'writers-performance-clean-'));
		t.after(() => rm(root, { recursive: true, force: true }));
		for (const relative of [
			'src',
			'packages-js',
			'tooling/manifest-runtime',
			'e2e/fixtures',
			'performance',
			'.storybook',
			'messages',
			'project.inlang/settings.json',
			'package.json',
			'vite.config.ts',
			'tsconfig.json',
			'tsconfig.performance.json',
			'playwright.performance.config.ts',
			'playwright.mounted-page-window.config.ts',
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
		// Keep workspace imports in the copy, while reusing installed third-party dependencies.
		const modules = path.join(root, 'node_modules');
		await mkdir(modules);
		const installed = await readdir(path.join(repository, 'node_modules'));
		for (const name of installed) {
			// SvelteKit's generated $app aliases must not point back to the owner's checkout.
			if (name === '@writers-ide' || name === '$app' || name === '.cache') {
				continue;
			}
			await symlink(path.join(repository, 'node_modules', name), path.join(modules, name));
		}
		await mkdir(path.join(modules, '@writers-ide'));
		for (const name of ['components', 'layout', 'plugins', 'tasks', 'word-processing']) {
			await symlink(
				path.join(root, 'packages-js', name),
				path.join(modules, '@writers-ide', name),
				process.platform === 'win32' ? 'junction' : 'dir',
			);
		}
		const runtime = path.join(root, 'src/lib/paraglide/runtime.js');
		const messages = path.join(root, 'src/lib/paraglide/messages.js');
		await assert.rejects(access(runtime), { code: 'ENOENT' });
		await assert.rejects(access(messages), { code: 'ENOENT' });
		await assert.rejects(access(path.join(root, '.svelte-kit')), { code: 'ENOENT' });
		await assert.rejects(access(path.join(modules, '$app')), { code: 'ENOENT' });
		assert.ok(process.env.npm_execpath, 'Run this test through pnpm test:locales');
		const output = execFileSync(process.env.npm_execpath, ['check:performance'], {
			cwd: root,
			timeout: 150_000,
			maxBuffer: 2_097_152,
			encoding: 'utf8',
		});
		assert.match(output, /svelte-check found 0 errors and 0 warnings/);
		await access(runtime);
		await access(messages);
	},
);
