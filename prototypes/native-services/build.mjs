import { realpathSync } from 'node:fs';
import { join } from 'node:path';
import { build } from 'vite';

const directory = realpathSync.native(import.meta.dirname);
const root = join(directory, 'frontend');

await build({
	configFile: false,
	root,
	base: './',
	publicDir: false,
	build: {
		outDir: join(directory, 'dist'),
		emptyOutDir: true,
		rolldownOptions: {
			input: ['workspace', 'probe', 'editor', 'consumer', 'capture-probe'].map((name) =>
				join(root, `${name}.html`),
			),
		},
	},
});
