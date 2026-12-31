import { join } from 'node:path';
import { build } from 'vite';
import { workspaceConfig } from './workspace-build.mjs';

const config = workspaceConfig();

await build({
	...config,
	base: './',
	build: {
		outDir: join(import.meta.dirname, 'dist'),
		emptyOutDir: true,
		rolldownOptions: {
			input: [
				'workspace',
				'probe',
				'editor',
				'consumer',
				'capture-probe',
				'count-editor',
				'count-consumer',
				'count-probe',
			].map((name) => join(config.root, `${name}.html`)),
		},
	},
});
