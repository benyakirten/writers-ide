import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { before, after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
import { loadReferencePlanner } from './parity/reference.mjs';
import { snapshot, target } from './parity/fixtures.mjs';

const repository = fileURLToPath(new URL('../../', import.meta.url));
const keys = ['editorIntegration', 'basicMenu'];
const wireComponents = ['editor-integration', 'basic-menu'];
let Planner;
let scratch;
let catalog;
let artifacts;

before(async () => {
	// Build the actual TypeScript implementation, not a second JS interpretation.
	Planner = await loadReferencePlanner(repository);
	scratch = await mkdtemp(path.join(os.tmpdir(), 'bundled-planner-parity-'));
	const descriptor = JSON.parse(
		await readFile(path.join(repository, 'src/lib/plugins/bundled/bundled-catalog.json'), 'utf8'),
	);
	assert.equal(descriptor.catalogId, 'writers-ide.bundled/1');
	assert.equal(descriptor.components.length, 2);
	assert.deepEqual(
		descriptor.components.map((row) => row.componentId),
		['editor', 'toolbar'],
	);
	const fingerprints = [];
	artifacts = [];
	// Installed-artifact provenance exists ONLY in the strict TypeScript fixture.
	// Transpile real bundled sources into disposable installed fixture artifacts.
	// Fingerprint their actual bytes; never load them or send provenance to Rust.
	const sources = [
		'src/lib/editor/prosemirror/word-processing.svelte.ts',
		'src/lib/editor/prosemirror/menu/basic/menu.ts',
	];
	for (const [index, component] of descriptor.components.entries()) {
		const artifactId = `installed-reference-${index}`;
		const installed = path.join(scratch, artifactId);
		await mkdir(installed);
		const entry = path.join(installed, `${component.entry}.js`);
		const source = await readFile(path.join(repository, sources[index]), 'utf8');
		const compiled = ts.transpileModule(source, {
			fileName: sources[index],
			compilerOptions: { target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext },
		});
		await writeFile(entry, compiled.outputText, { flag: 'wx' });
		const bytes = await readFile(entry);
		assert(bytes.length > 0);
		const fingerprint = createHash('sha256').update(bytes).digest('hex');
		const metadata = descriptor.packages.find((row) => row.packageId === component.packageId);
		fingerprints.push({ packageId: component.packageId, sha256: fingerprint });
		artifacts.push({
			packageId: component.packageId,
			artifactId,
			version: metadata.version,
			fingerprint,
		});
	}
	// This is the installed-fixture catalog shape required by EnablementPlanner.
	// The constructor validates the complete catalog, resolution and provenance.
	catalog = {
		schemaVersion: 1,
		caseId: 'bundled-adapter-parity-v1',
		supportedProfiles: descriptor.supportedProfiles,
		fingerprints,
		packages: descriptor.packages.map((row) => ({
			...row,
			displayName: row.packageId,
			description: 'Installed parity fixture.',
		})),
		components: descriptor.components.map((row) => ({
			...row,
			// Installed catalogs require literal JS paths, not bundled registration keys.
			entry: `${row.entry}.js`,
			displayName: row.componentId,
			description: 'Bundled component under test.',
		})),
		resolution: {
			components: descriptor.components.map((row) => ({
				...identity(row),
				blockers: [],
				dependencies: row.dependencies.map((edge) => ({
					alias: edge.alias,
					binding: 'same-window',
					issues: [],
				})),
			})),
			requiredOrder: descriptor.components.map(identity),
			requiredCycles: [],
		},
	};
});
after(async () => {
	if (scratch) {
		await rm(scratch, { recursive: true, force: true });
	}
});

function identity(row) {
	return { packageId: row.packageId, componentId: row.componentId };
}
function component(row) {
	const index = catalog.components.findIndex(
		(item) => item.packageId === row.packageId && item.componentId === row.componentId,
	);
	assert(index >= 0);
	return keys[index];
}
function wireComponent(row) {
	return wireComponents[keys.indexOf(component(row))];
}
function instance(status, blocked = false, setup = 'not-run', activationId = null) {
	return {
		status,
		activationId,
		history: { blocked, setup: status === 'active' ? 'succeeded' : setup },
		unavailableRequiredPublications: [],
	};
}
function observations() {
	const result = [];
	for (const editor of ['inactive', 'active', 'failed']) {
		for (const menu of ['inactive', 'active', 'failed']) {
			result.push({
				name: `${editor}-${menu}`,
				editorIntegration: instance(
					editor,
					false,
					'not-run',
					editor === 'active' ? 'editor-activation' : null,
				),
				basicMenu: instance(menu, false, 'not-run', menu === 'active' ? 'menu-activation' : null),
			});
		}
	}
	for (const setup of ['not-run', 'succeeded', 'failed']) {
		for (const blocked of [false, true]) {
			result.push({
				name: `history-${setup}-${blocked}`,
				editorIntegration: instance('inactive', blocked, setup),
				basicMenu: instance('failed', blocked, setup),
			});
		}
	}
	result.push({
		name: 'consumer-failed-provider-healthy',
		editorIntegration: instance('active', true, 'succeeded', 'editor-activation'),
		basicMenu: instance('failed', true, 'failed'),
	});
	result.push({
		name: 'provider-failed-consumer-healthy',
		editorIntegration: instance('failed', true, 'failed'),
		basicMenu: instance('active', false, 'succeeded', 'menu-activation'),
	});
	const publication = {
		name: 'required-publication-lost',
		editorIntegration: instance('active', false, 'succeeded', 'editor-activation'),
		basicMenu: instance('active', false, 'succeeded', 'menu-activation'),
	};
	publication.basicMenu.unavailableRequiredPublications = [
		{ alias: 'editor', activationId: 'editor-activation' },
	];
	result.push(publication);
	return result;
}
function referenceInput(choices, policy, observed) {
	const input = snapshot(catalog);
	input.artifacts = structuredClone(artifacts);
	input.projects = [];
	input.overrides = [];
	input.windows = [{ id: 'bundled-workspace', name: 'Workspace', openings: [] }];
	input.retryPolicy = policy;
	input.applications = catalog.components.map((row) => ({
		...identity(row),
		choice: choices[component(row)] ? 'enabled' : 'disabled',
	}));
	input.prerequisites = catalog.components.map((row) => ({
		...identity(row),
		projectId: null,
		blockers: [],
	}));
	input.instances = catalog.components.map((row) => ({
		...identity(row),
		projectId: null,
		windowId: 'bundled-workspace',
		openingId: null,
		...structuredClone(observed[component(row)]),
	}));
	return input;
}
function requests() {
	const result = [{ kind: 'recheck' }];
	for (const key of keys) {
		for (const enabled of [false, true]) {
			result.push({ kind: 'choice', component: wireComponents[keys.indexOf(key)], enabled });
		}
		result.push({ kind: 'retry', target: key });
	}
	for (const policy of ['automatic', 'manual']) {
		result.push({ kind: 'policy', policy });
	}
	return result;
}
function retryPermissions(result, request) {
	const granted = new Set();
	function visit(key) {
		const context = result.contexts.find((row) => component(row) === key);
		if (granted.has(key) || context.before !== 'enabled') {
			return;
		}
		granted.add(key);
		for (const required of context.required) {
			visit(component(required));
		}
	}
	if (request.kind === 'retry') {
		visit(request.target);
	}
	return granted;
}
function expectedProjection(input, request, observed, choices, policy) {
	let semanticRequest = { kind: 'recheck' };
	if (request.kind === 'choice') {
		const row = catalog.components[wireComponents.indexOf(request.component)];
		semanticRequest = {
			kind: 'application-choice',
			component: identity(row),
			choice: request.enabled ? 'enabled' : 'disabled',
		};
	} else if (request.kind === 'retry') {
		semanticRequest = {
			kind: 'retry',
			instance: target(input.instances[keys.indexOf(request.target)]),
		};
	}
	let result;
	try {
		result = new Planner(input, catalog.caseId).preview(semanticRequest);
	} catch (error) {
		// The Vite reference uses a data URL. Avoid printing its entire base64 bundle.
		throw new Error(`Reference rejected ${JSON.stringify(semanticRequest)}: ${error.message}`);
	}
	const policyOnly = request.kind === 'policy';
	const contexts = {};
	const instances = {};
	const work = {};
	const retry = retryPermissions(result, request);
	for (const row of result.contexts) {
		contexts[component(row)] = {
			before: row.before === 'enabled',
			effective: row.effective === 'enabled',
			blockers: row.blockers.map((blocker) => blocker.code),
			required: row.required.map(wireComponent),
		};
	}
	for (const row of result.instances) {
		const key = component(row);
		const action = policyOnly ? 'none' : row.action;
		instances[key] = {
			observed: observed[key],
			blockers: row.blockers.map((blocker) => blocker.code),
			action,
		};
		// Traverse the TypeScript result's required graph, not native adapter logic.
		const allowRetry = retry.has(key);
		work[key] = { action, target: key, activationId: observed[key].activationId, allowRetry };
	}
	const starts = policyOnly ? [] : result.starts.map(wireComponent);
	const stops = policyOnly ? [] : result.stops.map(wireComponent);
	if (request.kind === 'recheck') {
		return { contexts, instances, starts, stops, work };
	}
	const changes = result.changes.map((row) => ({
		component: wireComponent(row.component),
		before: row.before === 'enabled',
		after: row.after === 'enabled',
	}));
	let write = { kind: 'none' };
	if (request.kind === 'choice') {
		const edits = changes.map((row) => ({
			component: row.component,
			expected: row.before,
			enabled: row.after,
		}));
		if (edits.length === 0) {
			edits.push({
				component: request.component,
				expected: choices[keys[wireComponents.indexOf(request.component)]],
				enabled: request.enabled,
			});
		}
		write = { kind: 'choices', edits };
	} else if (policyOnly) {
		write = { kind: 'policy', expected: policy, policy: request.policy };
	}
	return {
		plan: {
			request,
			changes,
			contexts,
			instances,
			starts,
			stops,
			requiresConsent: result.requiresConsent,
		},
		work,
		write,
	};
}

test(
	'independent TypeScript planner matches the native bundled adapter',
	{ timeout: 240_000 },
	async (t) => {
		const cases = [];
		for (const editorIntegration of [false, true]) {
			for (const basicMenu of [false, true]) {
				const choices = { editorIntegration, basicMenu };
				for (const policy of ['automatic', 'manual']) {
					for (const observed of observations()) {
						const input = referenceInput(choices, policy, observed);
						for (const request of requests()) {
							const expected = expectedProjection(input, request, observed, choices, policy);
							const name = `${editorIntegration}/${basicMenu}/${policy}/${observed.name}/${JSON.stringify(request)}`;
							cases.push({
								name,
								choices,
								policy,
								observed: {
									editorIntegration: observed.editorIntegration,
									basicMenu: observed.basicMenu,
								},
								request,
								expected,
							});
						}
					}
				}
			}
		}
		assert(cases.length >= 100);
		const encoded = JSON.stringify({ reference: 'TypeScript EnablementPlanner', cases });
		assert(Buffer.byteLength(encoded) <= 16 * 1024 * 1024);
		const file = path.join(scratch, 'reference-cases.json');
		await writeFile(file, encoded, { flag: 'wx' });
		const output = execFileSync(
			'cargo',
			[
				'test',
				'--offline',
				'--locked',
				'--manifest-path',
				'src-tauri/Cargo.toml',
				'--lib',
				'plugin_management::planner::parity_tests::typescript_reference_cases',
				'--',
				'--ignored',
				'--exact',
			],
			{
				cwd: repository,
				env: { ...process.env, BUNDLED_PLANNER_PARITY_INPUT: file },
				encoding: 'utf8',
				timeout: 180_000,
				maxBuffer: 4 * 1024 * 1024,
			},
		);
		assert.match(
			output,
			/running 1 test\b/,
			'native parity module must be declared; zero tests is not parity',
		);
		assert.match(
			output,
			/test plugin_management::planner::parity_tests::typescript_reference_cases \.\.\. ok/,
		);
		assert.match(output, /test result: ok\. 1 passed; 0 failed; 0 ignored;/);
		t.diagnostic(
			`Compared ${cases.length} independently generated reference cases, including every Plan field and ordered work.`,
		);
	},
);
