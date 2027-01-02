// @vitest-environment node
import { beforeAll, describe, expect, it } from 'vitest';
import { execFileSync } from 'node:child_process';
import { closeSync, openSync, readSync } from 'node:fs';
import {
	captureManifestRuntimeCatalog,
	MANIFEST_RUNTIME_LIMITS,
	parseManifestRuntimeCatalog,
	type ManifestRuntimeCatalog,
} from './manifest-runtime-catalog';

const caseId = 'manifest-runtime-v1';
const encoder = new TextEncoder();
let bytes: Uint8Array;
let source: ManifestRuntimeCatalog;
type Path = readonly (string | number)[];
function copy(): unknown {
	return structuredClone(source);
}
function record(value: unknown): Record<string | number, unknown> {
	return value as Record<string | number, unknown>;
}
function at(value: unknown, path: Path): unknown {
	for (const part of path) {
		value = record(value)[part];
	}
	return value;
}
function set(value: unknown, path: Path, replacement: unknown): void {
	record(at(value, path.slice(0, -1)))[path[path.length - 1]] = replacement;
}
function capture(value: unknown): ManifestRuntimeCatalog {
	return captureManifestRuntimeCatalog(value, caseId);
}
const consumer: Path = ['components', 2];
const panel: Path = ['components', 3];
let resolvedPanel: Path;
let resolvedUnsupported: Path;

beforeAll(() => {
	execFileSync(process.execPath, ['tooling/manifest-runtime/generate.mjs'], {
		cwd: process.cwd(),
		timeout: 210_000,
		maxBuffer: 1_048_576,
	});
	const file = openSync('tooling/manifest-runtime/generated/catalog.json', 'r');
	try {
		const buffer = Buffer.alloc(MANIFEST_RUNTIME_LIMITS.jsonBytes + 1);
		let used = 0;
		while (used < buffer.length) {
			const count = readSync(file, buffer, used, buffer.length - used, null);
			if (count === 0) {
				break;
			}
			used += count;
		}
		bytes = buffer.subarray(0, used);
		source = parseManifestRuntimeCatalog(bytes, caseId);
		resolvedPanel = [
			'resolution',
			'components',
			source.resolution.components.findIndex((value) => value.componentId === 'panel'),
		];
		resolvedUnsupported = [
			'resolution',
			'components',
			source.resolution.components.findIndex((value) => value.componentId === 'unsupported'),
		];
	} finally {
		closeSync(file);
	}
}, 220_000);

describe('private manifest-runtime catalog boundary', () => {
	it('uses real verified Rust output at exact package/component caps', () => {
		expect(source.packages).toHaveLength(4);
		expect(source.components).toHaveLength(8);
		expect(source.resolution.components).toHaveLength(8);
		expect(
			source.components.find((value) => value.componentId === 'consumer')?.dependencies[0],
		).toMatchObject({
			alias: 'editor',
			provider: { packageId: '@fixture/services', componentId: 'editor' },
			version: '>=1.0.0 <2.0.0',
		});
		expect(
			source.resolution.components.find((value) => value.componentId === 'panel')?.dependencies,
		).toContainEqual({
			alias: 'wrong-version',
			binding: 'same-window',
			issues: [{ code: 'version-mismatch' }],
		});
		expect(
			source.components.find((value) => value.componentId === 'restricted')?.permissions,
		).toEqual([
			{ operation: 'project.files.list', resource: 'project' },
			{ operation: 'project.files.read', resource: 'project' },
			{ operation: 'external.open', resource: 'http-https' },
			{ operation: 'project.content.read', resource: 'project' },
		]);
		expect(source.components.find((value) => value.componentId === 'styled')?.styles).toEqual([
			'style.css',
		]);
	});

	it('copies every nested record and array and freezes the result', () => {
		const input = copy();
		const result = capture(input);
		set(input, ['components', 0, 'provides', 0, 'id'], 'mutated');
		set(input, [...resolvedUnsupported, 'blockers'], []);
		expect(result).toEqual(source);
		function frozen(value: unknown): void {
			if (value !== null && typeof value === 'object') {
				expect(Object.isFrozen(value)).toBe(true);
				Object.values(value).forEach(frozen);
			}
		}
		frozen(result);
	});

	it('checks encoded bytes before decoding or parsing, including exact-cap whitespace', () => {
		const exact = new Uint8Array(MANIFEST_RUNTIME_LIMITS.jsonBytes).fill(32);
		exact.set(bytes);
		expect(parseManifestRuntimeCatalog(exact, caseId)).toEqual(source);
		expect(() =>
			parseManifestRuntimeCatalog(
				new Uint8Array(MANIFEST_RUNTIME_LIMITS.jsonBytes + 1).fill(255),
				caseId,
			),
		).toThrow(/byte limit/);
		expect(() =>
			parseManifestRuntimeCatalog(
				encoder.encode('é'.repeat(MANIFEST_RUNTIME_LIMITS.jsonBytes / 2 + 1)),
				caseId,
			),
		).toThrow(/byte limit/);
		expect(() => parseManifestRuntimeCatalog(Uint8Array.of(255), caseId)).toThrow();
		expect(() => parseManifestRuntimeCatalog(encoder.encode('{'), caseId)).toThrow();
	});

	it('rejects unknown and missing fields at every DTO table depth', () => {
		const paths: Path[] = [
			[],
			['packages', 0],
			['components', 0],
			[...consumer, 'dependencies', 0],
			[...consumer, 'dependencies', 0, 'provider'],
			['components', 0, 'provides', 0],
			['components', 0, 'commands', 0],
			['components', 5, 'permissions', 0],
			[...consumer, 'dependencies', 0, 'apis', 0],
			[...consumer, 'dependencies', 0, 'commands', 0],
			['fingerprints', 0],
			['resolution'],
			[...resolvedPanel],
			[...resolvedUnsupported, 'blockers', 0],
			[...resolvedPanel, 'dependencies', 0],
			[...resolvedPanel, 'dependencies', 4, 'issues', 0],
		];
		for (const path of paths) {
			let input = copy();
			record(at(input, path)).unexpected = true;
			expect(() => capture(input)).toThrow();
			input = copy();
			const row = record(at(input, path));
			delete row[Object.keys(row)[0]];
			expect(() => capture(input)).toThrow();
		}
	});

	it('keeps content permissions bounded, distinct and project-only', () => {
		const content = { operation: 'project.content.read', resource: 'project' };
		const input = copy();
		const restricted = ['components', 5];
		const permissions = [...restricted, 'permissions'];
		const all = source.components[5].permissions;
		set(input, permissions, [...all, content]);
		expect(() => capture(input)).toThrow(/array limit/);
		set(input, permissions, [content, content]);
		expect(() => capture(input)).toThrow(/duplicate declaration/);
		set(input, permissions, [{ ...content, resource: 'http-https' }]);
		expect(() => capture(input)).toThrow(/permission pair/);
		set(input, permissions, [{ ...content, operation: 'project.history.read' }]);
		expect(() => capture(input)).toThrow();
		set(input, permissions, [content]);
		expect(capture(input).components[5].permissions).toEqual([content]);
		set(input, [...restricted, 'scope'], 'application');
		expect(() => capture(input)).toThrow(/application project permission/);
	});

	it('rejects malformed fields, enums and unsafe integers', () => {
		const changes: [Path, unknown][] = [
			[['schemaVersion'], 2],
			[['caseId'], 'stale'],
			[[...resolvedUnsupported, 'blockers', 0, 'code'], 'unknown'],
			[[...resolvedPanel, 'dependencies', 4, 'issues', 0, 'code'], 'unknown'],
			[['components', 0, 'commands', 0, 'major'], Number.MAX_SAFE_INTEGER + 1],
			[['components', 0, 'commands', 0, 'major'], 0],
			[['components', 0, 'commands', 0, 'major'], 1.5],
			[['components', 0, 'defaultEnabled'], 'false'],
			[['components', 0, 'scope'], 'window'],
			[['components', 0, 'capabilities'], ['native']],
			[['fingerprints', 0, 'sha256'], 'A'.repeat(64)],
			[['components', 0, 'description'], '\ud800'],
			[['components', 0, 'permissions'], [{ operation: 'external.open', resource: 'project' }]],
		];
		for (const [path, replacement] of changes) {
			const input = copy();
			set(input, path, replacement);
			expect(() => capture(input)).toThrow();
		}
	});

	it.each([
		'../../entry.js',
		'/entry.js',
		'https://host/entry.js',
		'dir\\entry.js',
		'entry.JS',
		'CON.js',
		'../entry.js',
	])('rejects unsafe literal entry %s', (entry) => {
		const input = copy();
		set(input, ['components', 0, 'entry'], entry);
		expect(() => capture(input)).toThrow();
	});

	it('preserves literal percent filenames, safe major boundaries and exact contract spelling', () => {
		const input = copy();
		set(input, ['components', 0, 'entry'], 'dist/%2e%2e.js');
		set(input, ['components', 0, 'provides', 0, 'id'], ' Case/敏感 ');
		set(input, ['components', 0, 'commands', 0, 'contractId'], ' Command/敏感 ');
		set(input, ['components', 0, 'commands', 0, 'major'], Number.MAX_SAFE_INTEGER);
		const result = capture(input);
		expect(result.components[0].entry).toBe('dist/%2e%2e.js');
		expect(result.components[0].provides[0].id).toBe(' Case/敏感 ');
		expect(result.components[0].commands[0].major).toBe(Number.MAX_SAFE_INTEGER);
	});

	it('preserves maximum canonical identities without a combined 256-byte limit', () => {
		const input = copy();
		const original = source.packages[0].packageId;
		const maximum = `@${'a'.repeat(256)}/${'b'.repeat(256)}`;
		expect(
			capture(JSON.parse(JSON.stringify(input).replaceAll(original, maximum))).packages[0]
				.packageId,
		).toHaveLength(514);
		expect(() =>
			capture(JSON.parse(JSON.stringify(input).replaceAll(original, `@${'a'.repeat(257)}/name`))),
		).toThrow();
	});

	it('rejects aggregate overflow and duplicate identities, contracts, aliases and profiles', () => {
		const paths: Path[] = [
			['packages'],
			['components'],
			['fingerprints'],
			['resolution', 'components'],
			['resolution', 'requiredOrder'],
			['supportedProfiles'],
			['components', 0, 'commands'],
			['components', 0, 'provides'],
			[...consumer, 'dependencies'],
			[...panel, 'dependencies', 0, 'commands'],
		];
		for (const path of paths) {
			const input = copy();
			const list = at(input, path) as unknown[];
			list.push(structuredClone(list[0]));
			expect(() => capture(input)).toThrow();
		}
	});

	it('rejects mismatched reference coverage', () => {
		const changes: [Path, unknown][] = [
			[['fingerprints'], []],
			[['components', 0, 'packageId'], 'missing'],
			[['resolution', 'components'], []],
			[['resolution', 'components', 0, 'componentId'], 'missing'],
			[['resolution', 'requiredOrder'], []],
			[['resolution', 'requiredCycles'], [[{ packageId: 'missing', componentId: 'missing' }]]],
			[['resolution', 'requiredCycles'], [[]]],
			[[...resolvedPanel, 'blockers'], [{ code: 'required-cycle', cycleIndex: 99 }]],
			[[...resolvedPanel, 'blockers'], [{ code: 'required-dependency', alias: 'unknown' }]],
			[[...resolvedPanel, 'dependencies', 0, 'alias'], 'unknown'],
		];
		for (const [path, replacement] of changes) {
			const input = copy();
			set(input, path, replacement);
			expect(() => capture(input)).toThrow();
		}
	});

	it('bounds copied object input by encoded JSON bytes too', () => {
		const input = copy();
		const dependencies = Array.from({ length: 32 }, (_, index) => ({
			alias: `absent-${index}`,
			provider: { packageId: `absent-${index}`, componentId: 'provider' },
			version: 'é'.repeat(32_768),
			optional: true,
			binding: 'instance',
			apis: [],
			commands: [],
		}));
		set(input, [...panel, 'dependencies'], dependencies);
		set(
			input,
			[...resolvedPanel, 'dependencies'],
			dependencies.map((value) => ({
				alias: value.alias,
				binding: null,
				issues: [{ code: 'missing-package' }],
			})),
		);
		expect(() => capture(input)).toThrow(/JSON byte limit/);
	});

	it('rejects accessors and sparse arrays without invoking getters', () => {
		const input = copy();
		let read = false;
		Object.defineProperty(input, 'caseId', {
			get: () => {
				read = true;
				return caseId;
			},
		});
		expect(() => capture(input)).toThrow();
		expect(read).toBe(false);
		const sparse = copy();
		delete record(at(sparse, ['components']))[0];
		expect(() => capture(sparse)).toThrow();
	});
});
