import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdir, open, rename, rm, writeFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import {
	MANIFEST_RUNTIME_LIMITS,
	parseManifestRuntimeCatalog,
} from '../../src/lib/plugins/manifest/manifest-runtime-catalog.ts';

export const MANIFEST_RUNTIME_CASE_ID = 'manifest-runtime-v1';
export const MANIFEST_RUNTIME_OUTPUT = fileURLToPath(
	new URL('./generated/catalog.json', import.meta.url),
);
const root = fileURLToPath(new URL('./', import.meta.url));
const manifest = fileURLToPath(new URL('./Cargo.toml', import.meta.url));
const binary = fileURLToPath(
	new URL(
		`./target/debug/manifest-runtime-fixture${process.platform === 'win32' ? '.exe' : ''}`,
		import.meta.url,
	),
);

/**
 * Acquire no more than cap + 1 bytes, even for a changing or unexpectedly large file.
 * @param {string} path
 */
export async function readManifestRuntimeCatalogBytes(path) {
	const file = await open(path, 'r');
	try {
		const buffer = Buffer.alloc(MANIFEST_RUNTIME_LIMITS.jsonBytes + 1);
		let used = 0;
		while (used < buffer.length) {
			const { bytesRead } = await file.read(buffer, used, buffer.length - used, null);
			if (bytesRead === 0) {
				break;
			}
			used += bytesRead;
		}
		if (used > MANIFEST_RUNTIME_LIMITS.jsonBytes) {
			throw new Error('Manifest-runtime handoff exceeds JSON byte limit');
		}
		return Uint8Array.from(buffer.subarray(0, used));
	} finally {
		await file.close();
	}
}

/** @param {string} path */
export async function readManifestRuntimeCatalogFile(
	path,
	expectedCaseId = MANIFEST_RUNTIME_CASE_ID,
) {
	return parseManifestRuntimeCatalog(await readManifestRuntimeCatalogBytes(path), expectedCaseId);
}

/** Called by fixture builds before they consume catalog.json. No downloads or plugin loading. */
export async function generateManifestRuntimeCatalog({ outFile = MANIFEST_RUNTIME_OUTPUT } = {}) {
	const [major, minor, patch] = process.versions.node.split('.').map(Number);
	const supported =
		major >= 26 ||
		(major === 24 && minor >= 15) ||
		(major === 22 && (minor > 22 || (minor === 22 && patch >= 2)));
	if (!supported) {
		throw new Error(
			'Manifest-runtime tooling requires a Node.js version supported by package.json',
		);
	}
	// Cargo's dependency acquisition is a separate, explicit setup step.
	execFileSync(
		'cargo',
		[
			'build',
			'--offline',
			'--locked',
			'--manifest-path',
			manifest,
			'--target-dir',
			fileURLToPath(new URL('./target', import.meta.url)),
		],
		{
			cwd: root,
			timeout: 180_000,
			maxBuffer: 1_048_576,
			encoding: 'utf8',
		},
	);
	const bytes = execFileSync(binary, [], {
		cwd: root,
		timeout: 30_000,
		maxBuffer: MANIFEST_RUNTIME_LIMITS.jsonBytes + 1,
	});
	const catalog = parseManifestRuntimeCatalog(bytes, MANIFEST_RUNTIME_CASE_ID);
	const path = resolve(outFile);
	await mkdir(dirname(path), { recursive: true });
	const temporary = `${path}.${randomUUID()}.tmp`;
	try {
		await writeFile(temporary, bytes, { flag: 'wx' });
		// Consumers see a complete file, not an interrupted producer write.
		await rename(temporary, path);
	} finally {
		await rm(temporary, { force: true });
	}
	return { path, bytes: Uint8Array.from(bytes), catalog };
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
	if (process.argv.length !== 2) {
		throw new Error('Usage: node tooling/manifest-runtime/generate.mjs');
	}
	const { path } = await generateManifestRuntimeCatalog();
	console.log(path);
}
