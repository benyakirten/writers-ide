import http from 'node:http';
import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { output } from './build.mjs';
/** @type {Record<string, string>} */
const mime = {
	'.html': 'text/html',
	'.js': 'text/javascript',
	'.json': 'application/json',
	'.css': 'text/css',
	'.svg': 'image/svg+xml',
	'.toml': 'text/plain',
};
/** @param {string} directory @param {string} prefix @returns {Promise<Map<string, Buffer>>} */
async function readTree(directory, prefix = '') {
	const buffers = new Map();
	for (const entry of await readdir(directory, { withFileTypes: true })) {
		const name = `${prefix}${entry.name}`;
		if (entry.isDirectory()) {
			for (const [child, bytes] of await readTree(path.join(directory, entry.name), `${name}/`)) {
				buffers.set(child, bytes);
			}
		} else if (entry.isFile()) {
			buffers.set(name, await readFile(path.join(directory, entry.name)));
		} else {
			throw new Error(`Unsupported fixture file: ${name}`);
		}
	}
	return buffers;
}
/** @param {string} directory @param {string} filename */
async function readAccepted(directory, filename) {
	const acceptedBytes = await readFile(path.join(directory, filename));
	/** @type {{snapshot: string, record: Record<string, string>}} */
	const accepted = JSON.parse(acceptedBytes.toString());
	const recordEntries = Object.entries(accepted.record);
	recordEntries.sort(([a], [b]) => a.localeCompare(b));
	const record = Object.fromEntries(recordEntries);
	const snapshot = createHash('sha256').update(JSON.stringify(record)).digest('hex');
	if (snapshot !== accepted.snapshot) {
		throw new Error('Accepted snapshot ID mismatch');
	}
	const packageBuffers = await readTree(path.join(directory, 'snapshots', snapshot));
	const packageNames = [...packageBuffers.keys()];
	packageNames.sort();
	const acceptedNames = Object.keys(record);
	acceptedNames.sort();
	if (JSON.stringify(packageNames) !== JSON.stringify(acceptedNames)) {
		throw new Error('Accepted snapshot file inventory mismatch');
	}
	for (const [name, bytes] of packageBuffers) {
		const digest = createHash('sha256').update(bytes).digest('hex');
		if (digest !== record[name]) {
			throw new Error(`Accepted snapshot integrity mismatch: ${name}`);
		}
	}
	return { acceptedBytes, snapshot, packageBuffers };
}
/** @param {string} directory @param {{sample?: boolean}} options */
export async function createFixtureServer(directory, { sample = false } = {}) {
	const { acceptedBytes, snapshot, packageBuffers } = await readAccepted(
		directory,
		'accepted.json',
	);
	// These owned buffers are never exposed or reread from disk after startup.
	// Frontend prefetch is only preliminary. Import/link fetches rely on this
	// immutable server and transport; prefetch cannot protect a replaced response.
	/** @type {Map<string, Buffer>} */
	const buffers = new Map([['/accepted.json', acceptedBytes]]);
	for (const name of ['index.html', 'unknown.js']) {
		buffers.set(`/${name}`, await readFile(path.join(directory, name)));
	}
	/** @type {[string, Map<string, Buffer>][]} */
	const trees = [
		['profile', await readTree(path.join(directory, 'profile'))],
		[`snapshots/${snapshot}`, packageBuffers],
	];
	if (sample) {
		const extra = await readAccepted(directory, 'sample-accepted.json');
		buffers.set('/sample-accepted.json', extra.acceptedBytes);
		trees.push([`snapshots/${extra.snapshot}`, extra.packageBuffers]);
	}
	for (const [prefix, tree] of trees) {
		for (const [name, bytes] of tree) {
			const segments = name.split('/');
			const encodedSegments = segments.map(encodeURIComponent);
			const encodedName = encodedSegments.join('/');
			buffers.set(`/${prefix}/${encodedName}`, bytes);
		}
	}
	return http.createServer((request, response) => {
		const url = new URL(request.url ?? '/', 'http://127.0.0.1:4179');
		if (url.search) {
			response.writeHead(400).end();
			return;
		}
		if (request.method !== 'GET' && request.method !== 'HEAD') {
			response.writeHead(405).end();
			return;
		}
		const pathname = url.pathname === '/' ? '/index.html' : url.pathname;
		const bytes = buffers.get(pathname);
		if (!bytes) {
			response.writeHead(404).end();
			return;
		}
		response.writeHead(200, {
			'Content-Type': mime[path.extname(pathname)] ?? 'application/octet-stream',
			'Content-Length': bytes.length,
			'Cache-Control': 'no-store',
		});
		response.end(request.method === 'HEAD' ? undefined : bytes);
	});
}
if (process.argv[1] === fileURLToPath(import.meta.url)) {
	const server = await createFixtureServer(output, { sample: true });
	server.listen(4179, '127.0.0.1');
	for (const signal of ['SIGINT', 'SIGTERM']) {
		process.on(signal, () => server.close());
	}
}
