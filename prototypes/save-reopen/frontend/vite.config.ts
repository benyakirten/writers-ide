import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
	root: fileURLToPath(new URL('.', import.meta.url)),
	base: './',
	plugins: [svelte({ configFile: false })],
	resolve: {
		alias: {
			$lib: fileURLToPath(new URL('../../../src/lib', import.meta.url)),
			'@': fileURLToPath(new URL('../../../src/lib', import.meta.url)),
		},
	},
	css: { postcss: { plugins: [] } },
	build: {
		outDir: '../dist',
		emptyOutDir: true,
	},
});
