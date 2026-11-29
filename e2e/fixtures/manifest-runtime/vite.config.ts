import { fileURLToPath } from 'node:url';
import { realpathSync } from 'node:fs';
import path from 'node:path';
import { paraglideVitePlugin } from '@inlang/paraglide-js';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';
import {
	generateManifestRuntimeCatalog,
	readManifestRuntimeCatalogBytes,
} from '../../../tooling/manifest-runtime/generate.mjs';

const directory = realpathSync.native(fileURLToPath(new URL('.', import.meta.url)));
const repository = path.resolve(directory, '../../..');

export default defineConfig({
	root: directory,
	tsconfig: path.join(directory, 'tsconfig.json'),
	plugins: [
		{
			name: 'manifest-runtime-producer',
			async buildStart() {
				const { path } = await generateManifestRuntimeCatalog();
				// Acquisition is bounded before these bytes enter the browser bundle.
				catalogBytes = [...(await readManifestRuntimeCatalogBytes(path))];
			},
			resolveId(id) {
				if (id === 'virtual:manifest-runtime-catalog') {
					return '\0manifest-runtime-catalog';
				}
			},
			load(id) {
				if (id === '\0manifest-runtime-catalog') {
					if (!catalogBytes) {
						throw new Error('Manifest producer did not complete');
					}
					return `export default new Uint8Array(${JSON.stringify(catalogBytes)});`;
				}
			},
		},
		paraglideVitePlugin({
			project: path.join(repository, 'project.inlang'),
			outdir: path.join(repository, 'src/lib/paraglide'),
			strategy: ['preferredLanguage', 'baseLocale'],
			outputStructure: 'message-modules',
		}),
		svelte({ configFile: false }),
	],
	publicDir: false,
	resolve: { alias: { $lib: path.join(repository, 'src/lib') } },
	css: { postcss: { plugins: [] } },
	build: {
		outDir: path.join(repository, 'node_modules/.cache/manifest-runtime-fixture'),
		emptyOutDir: true,
	},
});

let catalogBytes: number[] | undefined;
