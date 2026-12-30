import assert from 'node:assert/strict';
import { cp, mkdir, mkdtemp, open, readFile, rm, writeFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import {
	generateManifestRuntimeCatalog,
	MANIFEST_RUNTIME_CASE_ID,
	readManifestRuntimeCatalogBytes,
	readManifestRuntimeCatalogFile,
} from './generate.mjs';
import {
	MANIFEST_RUNTIME_LIMITS,
	parseManifestRuntimeCatalog,
} from '../../src/lib/plugins/manifest/manifest-runtime-catalog.ts';

const generated = await generateManifestRuntimeCatalog();

test('Git CRLF checkout preserves verified fixture bytes under repository attributes', async () => {
	const directory = await mkdtemp(join(tmpdir(), 'manifest-runtime-checkout-'));
	const fixturePath = 'tooling/manifest-runtime/fixtures';
	const sourceRoot = fileURLToPath(new URL('../../', import.meta.url));
	const fixtures = join(directory, fixturePath);
	function git(...args) {
		return execFileSync('git', ['-c', 'core.autocrlf=true', ...args], {
			cwd: directory,
			timeout: 10_000,
			maxBuffer: 1_048_576,
			stdio: 'pipe',
		});
	}
	try {
		await mkdir(join(directory, 'tooling/manifest-runtime'), { recursive: true });
		await cp(join(sourceRoot, fixturePath), fixtures, { recursive: true });
		git('init');
		// This index belongs only to the temporary repository. No commit is needed.
		git('add', '--', fixturePath);
		const serviceEntry = join(fixtures, 'packages/services/entry.js');
		const original = await readFile(serviceEntry);
		const crlf = Buffer.from(original.toString('utf8').replaceAll('\n', '\r\n'));
		await rm(fixtures, { recursive: true });
		git('checkout-index', '--all', '--force');
		assert.deepEqual(await readFile(serviceEntry), crlf);

		await cp(join(sourceRoot, '.gitattributes'), join(directory, '.gitattributes'));
		git('add', '--', '.gitattributes');
		await rm(join(directory, '.gitattributes'));
		await rm(fixtures, { recursive: true });
		git('checkout-index', '--all', '--force');
		const expectations = JSON.parse(await readFile(join(fixtures, 'expectations.json'), 'utf8'));
		for (const [name, expected] of Object.entries(expectations)) {
			for (const [file, record] of Object.entries(expected.files)) {
				const bytes = await readFile(join(fixtures, 'packages', name, file));
				assert.equal(bytes.length, record.byte_length, `${name}/${file} byte length`);
				const hash = createHash('sha256').update(bytes).digest('hex');
				assert.equal(hash, record.sha256, `${name}/${file} SHA-256`);
			}
		}
	} finally {
		await rm(directory, { recursive: true, force: true });
	}
});

test('real verified producer is deterministic and preserves normalized resolution', async () => {
	const second = await generateManifestRuntimeCatalog();
	assert.deepEqual(generated.bytes, second.bytes);
	assert.equal(generated.catalog.packages.length, 4);
	assert.equal(generated.catalog.components.length, 8);
	assert.deepEqual(await readManifestRuntimeCatalogFile(generated.path), generated.catalog);
	assert.equal(generated.catalog.packages[0].version, '1.2.3+fixture');
	const panel = generated.catalog.resolution.components.find(
		(value) => value.componentId === 'panel',
	);
	assert.deepEqual(panel.dependencies.find((value) => value.alias === 'wrong-version').issues, [
		{ code: 'version-mismatch' },
	]);
	assert.equal(
		panel.dependencies.find((value) => value.alias === 'selected').binding,
		'selected-project-lease',
	);
	assert.equal(Object.isFrozen(generated.catalog.components[0].dependencies), true);
});

test('file acquisition accepts exact cap and rejects cap + 1 before UTF-8 or JSON parsing', async () => {
	const directory = await mkdtemp(join(tmpdir(), 'manifest-runtime-'));
	try {
		const path = join(directory, 'catalog.json');
		const exact = Buffer.alloc(MANIFEST_RUNTIME_LIMITS.jsonBytes, 0x20);
		exact.set(generated.bytes);
		await writeFile(path, exact);
		assert.deepEqual(await readManifestRuntimeCatalogFile(path), generated.catalog);
		assert.equal(
			(await readManifestRuntimeCatalogBytes(path)).byteLength,
			MANIFEST_RUNTIME_LIMITS.jsonBytes,
		);
		await writeFile(path, Buffer.concat([exact, Buffer.from([0xff])]));
		await assert.rejects(readManifestRuntimeCatalogFile(path), /byte limit/);
		// A sparse huge file must also be refused without whole-file acquisition.
		const file = await open(path, 'r+');
		try {
			await file.truncate(1_073_741_824);
		} finally {
			await file.close();
		}
		await assert.rejects(readManifestRuntimeCatalogBytes(path), /byte limit/);
	} finally {
		await rm(directory, { recursive: true, force: true });
	}
});

test('UTF-8 byte length, malformed data and stale case/schema are rejected', () => {
	const encoded = new TextEncoder();
	assert.throws(
		() =>
			parseManifestRuntimeCatalog(
				encoded.encode('é'.repeat(MANIFEST_RUNTIME_LIMITS.jsonBytes / 2 + 1)),
				MANIFEST_RUNTIME_CASE_ID,
			),
		/byte limit/,
	);
	assert.throws(() => parseManifestRuntimeCatalog(Uint8Array.of(0xff), MANIFEST_RUNTIME_CASE_ID));
	assert.throws(() => parseManifestRuntimeCatalog(encoded.encode('{'), MANIFEST_RUNTIME_CASE_ID));
	assert.throws(() => parseManifestRuntimeCatalog(generated.bytes, 'stale-case'));
	const stale = JSON.parse(new TextDecoder().decode(generated.bytes));
	stale.schemaVersion = 2;
	assert.throws(() =>
		parseManifestRuntimeCatalog(encoded.encode(JSON.stringify(stale)), MANIFEST_RUNTIME_CASE_ID),
	);
});

test('producer CLI accepts no caller-selected package paths', () => {
	const binary = fileURLToPath(
		new URL(
			`./target/debug/manifest-runtime-fixture${process.platform === 'win32' ? '.exe' : ''}`,
			import.meta.url,
		),
	);
	assert.throws(() =>
		execFileSync(binary, ['../untrusted'], { timeout: 10_000, maxBuffer: 4096, stdio: 'pipe' }),
	);
});
