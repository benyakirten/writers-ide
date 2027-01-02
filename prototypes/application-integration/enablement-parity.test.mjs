import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { access, copyFile, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { before, after, test } from 'node:test';
import { loadReferencePlanner } from './parity/reference.mjs';
import { generateManifestRuntimeCatalog } from '../../tooling/manifest-runtime/generate.mjs';
import {
	cases,
	snapshot,
	graph,
	catalog,
	declaration,
	active,
	identity,
	application,
	project,
	recheck,
	retry,
} from './parity/fixtures.mjs';

const directory = fileURLToPath(new URL('.', import.meta.url));
const repository = path.resolve(directory, '../..');
const probe = path.join(
	directory,
	'src-tauri/target/debug',
	`enablement_planner_probe${process.platform === 'win32' ? '.exe' : ''}`,
);
let Planner;
let scratch;
let producer;

before(async () => {
	Planner = await loadReferencePlanner(repository);
	scratch = await mkdtemp(path.join(os.tmpdir(), 'enablement-parity-'));
	producer = await generateManifestRuntimeCatalog({ outFile: path.join(scratch, 'catalog.json') });
});
after(async () => {
	if (scratch) {
		await rm(scratch, { recursive: true, force: true });
	}
});

function native(input, request) {
	const output = execFileSync(probe, [], {
		input: JSON.stringify({ snapshot: input, request }),
		encoding: 'utf8',
		timeout: 10_000,
		maxBuffer: 1_048_704,
	});
	return JSON.parse(output);
}
function reference(input, request) {
	return new Planner(input, input.catalog.caseId).preview(request);
}
function parity(input, request, name) {
	const expected = reference(input, request);
	const actual = native(input, request);
	assert.equal(actual.ok, true, `${name}: ${JSON.stringify(actual)}`);
	// Object property order is not semantic. All array orders ARE compared, including
	// canonical sets, dependency order, blockers, edits, starts and stops.
	assert.deepEqual(actual.preview, JSON.parse(JSON.stringify(expected)), name);
	return expected;
}
function rejects(input, request, name) {
	assert.throws(() => reference(input, request), undefined, `TypeScript accepted ${name}`);
	const result = native(input, request);
	assert.deepEqual(result, { ok: false, error: { code: 'invalid-enablement-input' } }, name);
}

test('reference planner builds without generated SvelteKit configuration', async (t) => {
	const root = await mkdtemp(path.join(os.tmpdir(), 'enablement-parity-clean-'));
	t.after(() => rm(root, { recursive: true, force: true }));
	const source = path.join(root, 'src/lib/plugins');
	for (const file of [
		'enablement/planner/planner.ts',
		'enablement/planner/model.ts',
		'enablement/planner/snapshot.ts',
		'manifest/manifest-runtime-catalog.ts',
	]) {
		await mkdir(path.dirname(path.join(source, file)), { recursive: true });
		await copyFile(path.join(repository, 'src/lib/plugins', file), path.join(source, file));
	}
	await writeFile(path.join(root, 'tsconfig.json'), JSON.stringify({ extends: '$app/tsconfig' }));
	for (const generated of ['.svelte-kit', 'node_modules', 'src/lib/paraglide']) {
		await assert.rejects(access(path.join(root, generated)), { code: 'ENOENT' });
	}
	const CleanPlanner = await loadReferencePlanner(root);
	const input = snapshot(graph(true), 'enabled');
	const request = recheck;
	const clean = new CleanPlanner(input, input.catalog.caseId).preview(request);
	assert.deepEqual(clean, reference(input, request));
});

test('shared synthetic graphs match exact complete previews', () => {
	for (const entry of cases()) {
		parity(entry.snapshot, entry.request, entry.name);
	}
});

test('parity independently verifies no widening and exact Retry', () => {
	const input = snapshot(graph(true), 'enabled');
	for (const row of input.instances) {
		row.history.setup = 'failed';
	}
	const leaf = input.instances.find(
		(row) => row.componentId === 'leaf' && row.windowId === 'w1' && row.projectId === 'a',
	);
	const result = parity(input, retry(leaf), 'exact Retry closure');
	assert.deepEqual(
		result.starts.map((row) => row.componentId),
		['provider', 'consumer', 'leaf'],
	);
	assert(result.starts.every((row) => row.windowId === 'w1'));
	assert(result.starts.every((row) => row.projectId === 'a' || row.projectId === null));
	const closed = parity(
		snapshot(graph()),
		project('leaf', 'closed', 'enabled'),
		'unopened registration',
	);
	assert.equal(closed.starts.length, 0);
	assert.equal(closed.changes.length, 3);
	assert.equal(closed.requiresConsent, true);
	const cascade = parity(
		active(snapshot(graph(), 'enabled')),
		application('provider', 'disabled'),
		'cascade',
	);
	assert.equal(cascade.changes.length, 1);
	assert.equal(cascade.requiresConsent, true);
	assert(
		!cascade.stops.some((row) => row.componentId === 'optional' || row.componentId === 'unrelated'),
	);
});

test('content requirements survive catalog decoding and block the whole activation', () => {
	const files = { operation: 'project.files.read', resource: 'project' };
	const content = { operation: 'project.content.read', resource: 'project' };
	const all = [
		{ operation: 'project.files.list', resource: 'project' },
		files,
		{ operation: 'external.open', resource: 'http-https' },
		content,
	];
	const restricted = producer.catalog.components.find((row) => row.componentId === 'restricted');
	assert.equal(producer.catalog.schemaVersion, 1);
	assert.deepEqual(restricted.permissions, all);
	for (const permissions of [[files], [content], [files, content], all]) {
		const component = declaration('reader');
		component.permissions = permissions;
		const input = snapshot(catalog([component]), 'enabled');
		const result = parity(input, recheck, JSON.stringify(permissions));
		assert.deepEqual(result.starts, []);
		assert.equal(result.contexts.length, input.projects.length);
		for (const context of result.contexts) {
			assert.deepEqual(context.blockers, [{ code: 'native-unavailable' }]);
		}
	}
	for (const [name, permissions, scope] of [
		['duplicate content', [content, content]],
		['five permissions', [...all, content]],
		['wrong resource', [{ ...content, resource: 'http-https' }]],
		['unknown operation', [{ ...content, operation: 'project.content.write' }]],
		['application content', [content], 'application'],
	]) {
		const component = declaration('reader', scope);
		component.permissions = permissions;
		rejects(snapshot(catalog([component]), 'enabled'), recheck, name);
	}
});

test('real integrity/manifest/resolver producer data matches native planning', () => {
	for (const choice of ['disabled', 'enabled', 'unconfigured']) {
		const input = snapshot(producer.catalog, choice);
		parity(input, recheck, `real producer ${choice}`);
		for (const component of producer.catalog.components) {
			const id = { packageId: component.packageId, componentId: component.componentId };
			for (const choice of ['enabled', 'disabled']) {
				parity(
					input,
					{ kind: 'application-choice', component: id, choice },
					`real application ${JSON.stringify(id)} ${choice}`,
				);
			}
			if (component.scope === 'project') {
				parity(
					input,
					{ kind: 'project-choice', component: id, projectId: 'closed', choice: 'inherit' },
					`real inherit ${JSON.stringify(id)}`,
				);
			}
		}
	}
});

test('mixed histories, overrides and prerequisites retain exact request closure', () => {
	let seed = 0x12ab34cd;
	function next(max) {
		seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
		return seed % max;
	}
	for (let iteration = 0; iteration < 100; iteration++) {
		const input = snapshot(graph(next(2) === 0), 'enabled');
		input.retryPolicy = next(2) === 0 ? 'automatic' : 'manual';
		for (const row of input.applications) {
			row.choice = ['enabled', 'disabled', 'unconfigured'][next(3)];
		}
		for (const row of input.overrides) {
			row.choice = ['enabled', 'disabled', 'inherit'][next(3)];
		}
		for (const row of input.prerequisites) {
			row.blockers = [[], ['permission'], ['scope-review'], ['entry-unavailable']][next(4)];
		}
		for (const [index, row] of input.instances.entries()) {
			row.status = ['inactive', 'active', 'failed'][next(3)];
			row.activationId = row.status === 'active' ? `activation-${index}` : null;
			row.history.setup =
				row.status === 'active' ? 'succeeded' : ['not-run', 'succeeded', 'failed'][next(3)];
			row.history.blocked = next(2) === 0;
		}
		const requests = [
			recheck,
			retry(input.instances[next(input.instances.length)]),
			project('leaf', ['a', 'b', 'closed'][next(3)], ['enabled', 'disabled', 'inherit'][next(3)]),
			application('provider', next(2) === 0 ? 'enabled' : 'disabled'),
		];
		parity(input, requests[iteration % requests.length], `mixed state ${iteration}`);
	}
});

test('maximum complete population and Unicode ordering match', () => {
	const components = Array.from({ length: 8 }, (_, index) => declaration(`component-${index}`));
	const input = snapshot(catalog(components), 'enabled');
	input.projects.push({ id: 'fourth', name: 'Fourth registration' });
	for (const component of components) {
		input.overrides.push({
			...identity(component.componentId),
			projectId: 'fourth',
			choice: 'inherit',
		});
		input.prerequisites.push({
			...identity(component.componentId),
			projectId: 'fourth',
			blockers: [],
		});
	}
	const result = parity(input, recheck, 'eight components, four registrations, 32 slots');
	assert.equal(result.contexts.length, 32);
	assert.equal(result.instances.length, 32);
	assert.equal(result.starts.length, 32);
	const unicode = snapshot(graph(true), 'enabled');
	for (const row of unicode.windows) {
		const old = row.id;
		row.id = old === 'w1' ? '𐀀' : '';
		for (const instance of unicode.instances) {
			if (instance.windowId === old) {
				instance.windowId = row.id;
			}
		}
	}
	unicode.source.association = '\u0085';
	parity(unicode, recheck, 'UTF-16 set order and ECMAScript trim');
	unicode.source.association = '\ufeff';
	rejects(unicode, recheck, 'BOM-only text');
});

test('strict snapshot/request rejection agrees with TypeScript', () => {
	const original = snapshot(graph(true));
	const mutations = [];
	function mutation(name, change) {
		mutations.push({ name, change });
	}
	for (const field of Object.keys(original)) {
		mutation(`missing ${field}`, (input) => {
			delete input[field];
		});
	}
	mutation('incomplete', (input) => {
		input.complete = false;
	});
	mutation('unknown field', (input) => {
		input.extra = true;
	});
	mutation('unsafe revision', (input) => {
		input.source.revision = 2 ** 53;
	});
	mutation('fractional revision', (input) => {
		input.source.revision = 1.1;
	});
	mutation('negative revision', (input) => {
		input.source.revision = -1;
	});
	mutation('source unknown field', (input) => {
		input.source.extra = null;
	});
	for (const field of [
		'artifacts',
		'projects',
		'windows',
		'applications',
		'overrides',
		'prerequisites',
		'instances',
	]) {
		mutation(`duplicate ${field}`, (input) => {
			input[field].push(structuredClone(input[field][0]));
		});
		if (field !== 'windows' && field !== 'projects') {
			mutation(`incomplete ${field}`, (input) => {
				input[field].pop();
			});
		}
		mutation(`unknown ${field} field`, (input) => {
			input[field][0].extra = true;
		});
	}
	mutation('artifact version mismatch', (input) => {
		input.artifacts[0].version = '2.0.0';
	});
	mutation('artifact fingerprint mismatch', (input) => {
		input.artifacts[0].fingerprint = 'b'.repeat(64);
	});
	mutation('unknown project opening', (input) => {
		input.windows[0].openings[0].projectId = 'unknown';
	});
	mutation('duplicate opening across windows', (input) => {
		input.windows[1].openings[0].id = input.windows[0].openings[0].id;
	});
	mutation('duplicate registration in window', (input) => {
		input.windows[0].openings[1].projectId = 'a';
	});
	mutation('unknown application component', (input) => {
		input.applications[0].componentId = 'unknown';
	});
	mutation('unknown override project', (input) => {
		input.overrides[0].projectId = 'unknown';
	});
	mutation('invalid project choice', (input) => {
		input.overrides[0].choice = 'unconfigured';
	});
	mutation('duplicate gate', (input) => {
		input.prerequisites[0].blockers = ['permission', 'permission'];
	});
	mutation('unknown gate', (input) => {
		input.prerequisites[0].blockers = ['unknown'];
	});
	mutation('missing publication history', (input) => {
		delete input.instances[0].unavailableRequiredPublications;
	});
	mutation('active without identity/setup', (input) => {
		input.instances[0].status = 'active';
	});
	mutation('inactive retains identity', (input) => {
		input.instances[0].activationId = 'old';
	});
	mutation('history unknown field', (input) => {
		input.instances[0].history.extra = true;
	});
	mutation('empty source identity', (input) => {
		input.source.association = ' ';
	});
	mutation('oversized name', (input) => {
		input.projects[0].name = 'é'.repeat(513);
	});
	mutation('unknown catalog field', (input) => {
		input.catalog.extra = true;
	});
	mutation('wrong catalog schema', (input) => {
		input.catalog.schemaVersion = 2;
	});
	mutation('bad machine identifier', (input) => {
		input.catalog.components[0].componentId = 'Bad_Id';
	});
	mutation('invalid resource path', (input) => {
		input.catalog.components[0].entry = '../entry.js';
	});
	mutation('unreported missing provider', (input) => {
		input.catalog.components[1].dependencies[0].provider.componentId = 'missing';
	});
	mutation('duplicate resolution', (input) => {
		input.catalog.resolution.components[1] = input.catalog.resolution.components[0];
	});
	mutation('resolution missing alias', (input) => {
		input.catalog.resolution.components[1].dependencies = [];
	});
	mutation('bad cycle index', (input) => {
		input.catalog.resolution.components[0].blockers = [{ code: 'required-cycle', cycleIndex: 0 }];
	});
	mutation('eligible order missing', (input) => {
		input.catalog.resolution.requiredOrder.pop();
	});
	for (const { name, change } of mutations) {
		const input = structuredClone(original);
		change(input);
		rejects(input, recheck, name);
	}
	for (const request of [
		{ kind: 'recheck', extra: true },
		{ kind: 'unknown' },
		application('unknown', 'enabled'),
		application('leaf', 'unconfigured'),
		project('provider', 'a', 'enabled'),
		project('leaf', 'missing', 'inherit'),
		{
			kind: 'retry',
			instance: { ...retry(original.instances[0]).instance, windowId: 'old-window' },
		},
	]) {
		rejects(original, request, JSON.stringify(request));
	}
});

test('unavailable publication requires the exact active required provider', () => {
	const input = active(snapshot(graph(true), 'enabled'));
	const consumer = input.instances.find((v) => v.componentId === 'consumer' && v.windowId === 'w1');
	const provider = input.instances.find((v) => v.componentId === 'provider' && v.windowId === 'w1');
	consumer.unavailableRequiredPublications = [
		{ alias: 'provider', activationId: provider.activationId },
	];
	parity(input, recheck, 'valid publication loss');
	for (const alias of ['unknown', 'provider']) {
		const bad = structuredClone(input);
		const row = bad.instances.find((v) => v.componentId === 'consumer' && v.windowId === 'w1');
		row.unavailableRequiredPublications = [{ alias, activationId: 'old-activation' }];
		rejects(bad, recheck, `invalid publication ${alias}`);
	}
	const optional = input.instances.find((v) => v.componentId === 'optional' && v.windowId === 'w1');
	optional.unavailableRequiredPublications = [
		{ alias: 'provider', activationId: provider.activationId },
	];
	rejects(input, recheck, 'optional publication cannot be required');
});

test('probe bounds encoded input and strictly validates its envelope', () => {
	for (const input of [
		'{}',
		'{"snapshot":{},"request":{},"extra":true}',
		'{"snapshot":{},"snapshot":{},"request":{}}',
		'[1]',
		'{',
	]) {
		const output = execFileSync(probe, [], {
			input,
			encoding: 'utf8',
			timeout: 10_000,
			maxBuffer: 1024,
		});
		assert.deepEqual(JSON.parse(output), { ok: false, error: { code: 'invalid-envelope' } });
	}
	const output = execFileSync(probe, [], {
		input: ' '.repeat(8 * 1024 * 1024 + 1),
		encoding: 'utf8',
		timeout: 10_000,
		maxBuffer: 1024,
	});
	assert.deepEqual(JSON.parse(output), { ok: false, error: { code: 'encoded-limit' } });
});
