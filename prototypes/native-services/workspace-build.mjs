import { realpathSync } from 'node:fs';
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
export async function workspaceBuild() {
	const config = workspaceConfig();
	const bundle = await build({
		...config,
		build: {
			write: false,
			lib: {
				entry: join(config.root, 'word-count/workspace.ts'),
				formats: ['es'],
				fileName: 'workspace',
			},
		},
	});
	return [bundle].flat().flatMap((result) => result.output);
}
