import { readFileSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { svelte, vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import { build } from 'vite';

export function workspaceConfig() {
	const directory = realpathSync.native(import.meta.dirname);
	const root = join(directory, 'frontend');
	const lib = join(directory, '../../src/lib');
	return {
		configFile: false,
		root,
		publicDir: false,
		plugins: [svelte({ configFile: false, preprocess: vitePreprocess() })],
		resolve: { alias: { $lib: lib, '@': lib } },
	};
}

// Build a browser-only entry in memory, never in the packaged fixture's dist directory.
export async function workspaceBuild(entry = 'word-count/workspace.ts') {
	const config = workspaceConfig();
	const bundle = await build({
		...config,
		build: {
			write: false,
			lib: {
				entry: join(config.root, entry),
				formats: ['es'],
				fileName: 'workspace',
			},
		},
	});
	return [bundle].flat().flatMap((result) => result.output);
}

export async function browserPage(browser, assets) {
	const config = readFileSync(new URL('./src-tauri/tauri.conf.json', import.meta.url), 'utf8');
	const { csp } = JSON.parse(config).app.security;
	const page = await browser.newPage();
	page.setDefaultTimeout(8000);
	const errors = [];
	page.on('pageerror', (error) => errors.push(error.message));
	await page.route('**/*', (route) => {
		const path = new URL(route.request().url()).pathname;
		if (path === '/') {
			return route.fulfill({
				contentType: 'text/html',
				headers: { 'Content-Security-Policy': csp },
				body: '<!doctype html><link rel="stylesheet" href="/workspace.css"><body></body>',
			});
		}
		const asset = assets.find((item) => `/${item.fileName}` === path);
		if (!asset) {
			return route.abort();
		}
		return asset.type === 'chunk'
			? route.fulfill({ contentType: 'text/javascript', body: asset.code })
			: route.fulfill({ contentType: 'text/css', body: asset.source });
	});
	return { page, errors };
}
