import { Buffer } from 'node:buffer';

export function encodeFull({ points, active }) {
	return toBytes({ kind: 'full', active, points });
}

export function encodePerItem({ points, active }) {
	const versions = [];
	const index = new Map();
	function versionOf(item) {
		const existing = index.get(item);
		if (existing !== undefined) {
			return existing;
		}
		const id = versions.length;
		versions.push(item);
		index.set(item, id);
		return id;
	}
	function referencePoint({ id, parent, items }) {
		const refs = items.map(versionOf);
		return { id, parent, refs };
	}
	const catalog = points.map(referencePoint);
	return toBytes({ kind: 'per-item', active, points: catalog, versions });
}

function toBytes(data) {
	const json = JSON.stringify(data);
	return Buffer.from(json, 'utf8');
}

function checkItems(items) {
	if (!Array.isArray(items)) {
		throw new Error('Invalid stored items');
	}
	const seen = new Set();
	for (const item of items) {
		if (!item || typeof item.id !== 'string' || seen.has(item.id)) {
			throw new Error('Invalid or duplicate stored item ID');
		}
		seen.add(item.id);
	}
}

function checkRefs(refs, versions) {
	if (!Array.isArray(refs)) {
		throw new Error('Missing item version references');
	}
	const seen = new Set();
	for (const ref of refs) {
		if (!Number.isInteger(ref) || ref < 0 || ref >= versions.length) {
			throw new Error('Missing item version');
		}
		const id = versions[ref].id;
		if (seen.has(id)) {
			throw new Error('Duplicate referenced item ID');
		}
		seen.add(id);
	}
}

export function openHistory(bytes) {
	const json = bytes.toString('utf8');
	const data = JSON.parse(json);
	if (!data || !Array.isArray(data.points) || !['full', 'per-item'].includes(data.kind)) {
		throw new Error('Invalid history snapshot');
	}
	const { kind, active, points, versions } = data;
	if (kind === 'per-item') {
		if (!Array.isArray(versions)) {
			throw new Error('Missing item version table');
		}
		for (const item of versions) {
			if (!item || typeof item.id !== 'string') {
				throw new Error('Invalid stored item version');
			}
		}
	}
	const byId = new Map();
	for (const [index, point] of points.entries()) {
		if (
			!point ||
			typeof point.id !== 'string' ||
			byId.has(point.id) ||
			(index === 0 ? point.parent !== null : !byId.has(point.parent))
		) {
			throw new Error('Invalid history point or parent');
		}
		if (kind === 'full') {
			checkItems(point.items);
		} else {
			checkRefs(point.refs, versions);
		}
		byId.set(point.id, point);
	}
	if (!byId.has(active)) {
		throw new Error('Missing active history point');
	}

	function readPoint(id) {
		const point = byId.get(id);
		if (!point) {
			throw new Error('Unknown history point');
		}
		if (kind === 'full') {
			return point;
		}
		const items = point.refs.map((ref) => versions[ref]);
		return { id: point.id, parent: point.parent, items };
	}

	return { active, pointIds: Array.from(byId.keys()), readPoint };
}
