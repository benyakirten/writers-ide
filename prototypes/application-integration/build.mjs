import assert from 'node:assert/strict';
import { realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { build } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { paraglideVitePlugin } from '@inlang/paraglide-js';

// Vite's root and Rolldown's entry IDs must use the same Windows long-path spelling.
export const directory = realpathSync.native(fileURLToPath(new URL('.', import.meta.url)));
export const fixtureTsconfig = path.join(directory, 'tsconfig.json');
const repository = path.resolve(directory, '../..');
export function fixtureParaglide() {
	return paraglideVitePlugin({
		project: path.join(repository, 'project.inlang'),
		outdir: path.join(repository, 'src/lib/paraglide'),
		strategy: ['preferredLanguage', 'baseLocale'],
		outputStructure: 'message-modules',
	});
}
export function assertManagerGraph(modules) {
	for (const id of modules) {
		assert(
			!/\/packages-js\/|\/src\/lib\/(?:plugins|editor)\/|\/node_modules\/(?:\.pnpm\/)?(?:@writers-ide|prosemirror|svelte)[/+@]/.test(
				id,
			),
			`Manager imports forbidden module: ${id}`,
		);
	}
}
export function assertShutdownGraph(modules) {
	const ids = [...modules];
	assertManagerGraph(ids);
	for (const id of ids) {
		assert(
			!/\/frontend\/(?:ui|wire|manager(?:-model)?|workspace(?:-transport)?|probe)\.(?:mjs|html)(?:\?|$)|(?:^|\/)settings(?:[./-]|$)|command-resource-settings/.test(
				id,
			),
			`Shutdown imports forbidden initialization module: ${id}`,
		);
	}
}
export function assertLifecycleGraph(modules) {
	for (const original of modules) {
		const id = original.replaceAll('\\', '/');
		const lifecycleSource = /\/frontend\/lifecycle-[a-z-]+\.(?:mjs|html)(?:\?|$)/.test(id);
		const tauriCore =
			/\/node_modules\/(?:\.pnpm\/[^/]+\/node_modules\/)?@tauri-apps\/api\/core\.(?:js|mjs)(?:\?|$)/.test(
				id,
			);
		const tauriRuntimeHelper =
			/\/node_modules\/(?:\.pnpm\/[^/]+\/node_modules\/)?@tauri-apps\/api\/external\/tslib\/tslib\.es6\.js(?:\?|$)/.test(
				id,
			);
		const runtimeId = id.startsWith('\u0000') ? id.slice(1) : id;
		const buildRuntime = /^(?:vite\/|rolldown\/runtime)/.test(runtimeId);
		assert(
			lifecycleSource || tauriCore || tauriRuntimeHelper || buildRuntime,
			`Lifecycle imports forbidden module: ${original}`,
		);
		assert(
			!/svelte|packages-js|\/src\/lib\//i.test(id),
			`Lifecycle imports forbidden dependency: ${original}`,
		);
	}
}
export function auditEntryGraph({ graphs, entry, getModuleInfo, audit = assertLifecycleGraph }) {
	assert(graphs[entry]?.entry, `Missing graph entry ${entry}`);
	const sourceIds = new Set();
	function visitSource(id) {
		if (sourceIds.has(id)) {
			return;
		}
		sourceIds.add(id);
		const info = getModuleInfo(id);
		assert(info, `Missing source module ${id}`);
		[...info.importedIds, ...info.dynamicallyImportedIds].forEach(visitSource);
	}
	visitSource(graphs[entry].entry);
	audit(sourceIds);
	const seen = new Set();
	function visitChunk(name) {
		if (seen.has(name)) {
			return;
		}
		seen.add(name);
		assert(graphs[name], `Missing emitted import ${name}`);
		audit(graphs[name].modules);
		graphs[name].imports.forEach(visitChunk);
	}
	visitChunk(entry);
	return sourceIds;
}
export async function buildFixture({ outDir = path.join(directory, 'dist'), write = true } = {}) {
	const graphs = {};
	const entryPairs = [
		'manager',
		'workspace',
		'probe',
		'shutdown',
		'lifecycle-workspace',
		'lifecycle-status',
	].map((role) => [role, path.join(directory, `frontend/${role}.html`)]);
	const input = Object.fromEntries(entryPairs);
	function generateBundle(_options, bundle) {
		for (const [name, output] of Object.entries(bundle)) {
			if (output.type !== 'chunk') {
				continue;
			}
			graphs[name] = {
				imports: [...output.imports, ...output.dynamicImports],
				modules: Object.keys(output.modules),
				entry: output.facadeModuleId,
			};
		}
		for (const [role, audit] of [
			['manager', assertManagerGraph],
			['shutdown', assertShutdownGraph],
			['lifecycle-workspace', assertLifecycleGraph],
			['lifecycle-status', assertLifecycleGraph],
		]) {
			const entry = Object.keys(graphs).find((name) =>
				graphs[name].entry?.endsWith(`/${role}.html`),
			);
			assert(entry, `Missing ${role} entry`);
			const sourceIds = auditEntryGraph({
				graphs,
				entry,
				audit,
				getModuleInfo: (id) => this.getModuleInfo(id),
			});
			this.emitFile({
				type: 'asset',
				fileName: `${role}-source-graph.json`,
				source: JSON.stringify([...sourceIds], null, 2),
			});
		}
		this.emitFile({
			type: 'asset',
			fileName: 'import-graph.json',
			source: JSON.stringify(graphs, null, 2),
		});
	}
	const result = await build({
		configFile: false,
		tsconfig: fixtureTsconfig,
		root: path.join(directory, 'frontend'),
		base: './',
		publicDir: false,
		logLevel: 'warn',
		resolve: { alias: { $lib: path.join(repository, 'src/lib') } },
		plugins: [
			fixtureParaglide(),
			svelte({ configFile: false }),
			{
				name: 'fixture-manager-graph-audit',
				generateBundle,
			},
		],
		build: {
			outDir,
			write,
			emptyOutDir: true,
			target: 'es2022',
			minify: false,
			rollupOptions: {
				input,
			},
		},
	});
	return { result, graphs };
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	await buildFixture();
}
