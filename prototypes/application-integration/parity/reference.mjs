import assert from 'node:assert/strict';
import { realpathSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';

export async function loadReferencePlanner(repository) {
	const root = realpathSync.native(repository);
	// Use the installed Vite pipeline without app startup or executable entries.
	const bundle = await build({
		configFile: false,
		tsconfig: realpathSync.native(fileURLToPath(new URL('../tsconfig.json', import.meta.url))),
		root,
		logLevel: 'error',
		build: {
			write: false,
			minify: false,
			target: 'esnext',
			lib: {
				entry: path.join(root, 'src/lib/plugins/enablement/planner/planner.ts'),
				formats: ['es'],
				fileName: 'reference',
			},
		},
	});
	const outputs = Array.isArray(bundle) ? bundle : [bundle];
	const chunks = outputs
		.flatMap((output) => output.output)
		.filter((output) => output.type === 'chunk');
	assert.equal(chunks.length, 1);
	const reference = await import(
		`data:text/javascript;base64,${Buffer.from(chunks[0].code).toString('base64')}`
	);
	return reference.EnablementPlanner;
}
