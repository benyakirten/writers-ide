import { Buffer } from 'node:buffer';
import { constants, DatabaseSync } from 'node:sqlite';
import { TextDecoder } from 'node:util';

const schema = `
	CREATE TABLE points (
		point_key INTEGER PRIMARY KEY,
		id TEXT NOT NULL UNIQUE,
		parent_key INTEGER REFERENCES points(point_key)
	) STRICT;
	CREATE TABLE history_heads (
		singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
		active_key INTEGER NOT NULL REFERENCES points(point_key)
	) STRICT;
	CREATE TABLE item_versions (
		version INTEGER PRIMARY KEY,
		kind TEXT NOT NULL CHECK (kind IN ('book', 'chapter', 'note')),
		parent_id TEXT,
		position INTEGER NOT NULL,
		title TEXT NOT NULL,
		references_json TEXT
	) STRICT;
	CREATE TABLE item_bodies (
		version INTEGER PRIMARY KEY,
		payload BLOB NOT NULL
	) STRICT;
	CREATE TABLE point_items (
		point_key INTEGER NOT NULL REFERENCES points(point_key),
		item_id TEXT NOT NULL,
		ordinal INTEGER NOT NULL,
		version INTEGER NOT NULL REFERENCES item_versions(version),
		body_version INTEGER REFERENCES item_bodies(version),
		PRIMARY KEY (point_key, item_id),
		UNIQUE (point_key, ordinal)
	) STRICT, WITHOUT ROWID;
`;

const bodyQuery = `
	SELECT body.version, metadata.kind, body.payload
	FROM points AS point
	JOIN point_items AS link ON link.point_key = point.point_key
	JOIN item_versions AS metadata ON metadata.version = link.version
	JOIN item_bodies AS body ON body.version = link.body_version
	WHERE point.id = ? AND link.item_id = ?
`;

function encodeBody(item) {
	if (item.kind === 'chapter') {
		const json = JSON.stringify(item.content);
		return Buffer.from(json, 'utf8');
	}
	if (item.kind === 'note') {
		return Buffer.from(item.text, 'utf8');
	}
	return null;
}

function seed(database, { points, active }) {
	const insertPoint = database.prepare('INSERT INTO points VALUES (?, ?, ?)');
	const insertVersion = database.prepare('INSERT INTO item_versions VALUES (?, ?, ?, ?, ?, ?)');
	const insertLink = database.prepare('INSERT INTO point_items VALUES (?, ?, ?, ?, ?)');
	const insertBody = database.prepare('INSERT INTO item_bodies VALUES (?, ?)');
	const insertHeads = database.prepare('INSERT INTO history_heads VALUES (1, ?)');
	const pointKeys = new Map();
	const versions = new Map();
	let bodyCount = 0;

	function versionsOf(item) {
		const existing = versions.get(item);
		if (existing !== undefined) {
			return existing;
		}
		const version = versions.size + 1;
		const references = item.references === undefined ? null : JSON.stringify(item.references);
		insertVersion.run(version, item.kind, item.parentId, item.position, item.title, references);
		const payload = encodeBody(item);
		const bodyVersion = payload === null ? null : version;
		if (bodyVersion !== null) {
			insertBody.run(bodyVersion, payload);
			bodyCount++;
		}
		const itemVersions = { version, bodyVersion };
		versions.set(item, itemVersions);
		return itemVersions;
	}

	for (const [index, { id, parent, items }] of points.entries()) {
		const pointKey = index + 1;
		const parentKey = parent === null ? null : pointKeys.get(parent);
		if (parentKey === undefined) {
			throw new Error(`Unknown parent history point: ${parent}`);
		}
		insertPoint.run(pointKey, id, parentKey);
		pointKeys.set(id, pointKey);
		for (const [ordinal, item] of items.entries()) {
			const { version, bodyVersion } = versionsOf(item);
			insertLink.run(pointKey, item.id, ordinal, version, bodyVersion);
		}
	}

	const activeKey = pointKeys.get(active);
	if (activeKey === undefined) {
		throw new Error('Missing active history point');
	}
	insertHeads.run(activeKey);
	return { pointCount: points.length, bodyCount };
}

export function writeSelectiveHistory(path, workload) {
	const database = new DatabaseSync(path);
	try {
		database.exec('BEGIN');
		database.exec(schema);
		const counts = seed(database, workload);
		database.exec('COMMIT');
		return counts;
	} finally {
		// Closing also rolls back an incomplete seed.
		database.close();
	}
}

function catalogItem({
	id,
	parentId,
	position,
	kind,
	title,
	referencesJson,
	version,
	bodyVersion,
}) {
	const item = { id, parentId, position, kind, title };
	if (referencesJson !== null) {
		item.references = JSON.parse(referencesJson);
	}
	item.version = version;
	item.bodyVersion = bodyVersion;
	return item;
}

function openReader(database) {
	const { SQLITE_READ, SQLITE_DENY, SQLITE_OK } = constants;
	// This harness requires Node 26 and fails closed without SQLite authorizer support.
	if (
		typeof database.setAuthorizer !== 'function' ||
		![SQLITE_READ, SQLITE_DENY, SQLITE_OK].every(Number.isInteger)
	) {
		throw new Error('Selective history requires Node 26 with node:sqlite authorizer support');
	}

	let fetchingBody = false;
	function authorize(action, table) {
		if (action === SQLITE_READ && table.toLowerCase() === 'item_bodies' && !fetchingBody) {
			return SQLITE_DENY;
		}
		return SQLITE_OK;
	}
	database.setAuthorizer(authorize);

	const activePoint = database.prepare(`
		SELECT point.id
		FROM history_heads AS heads
		JOIN points AS point ON point.point_key = heads.active_key
		WHERE heads.singleton = 1
	`);
	const pointById = database.prepare(`
		SELECT point.point_key AS pointKey, point.id, parent.id AS parent
		FROM points AS point
		LEFT JOIN points AS parent ON parent.point_key = point.parent_key
		WHERE point.id = ?
	`);
	const itemsByPoint = database.prepare(`
		SELECT link.item_id AS id, metadata.parent_id AS parentId, metadata.position,
			metadata.kind, metadata.title, metadata.references_json AS referencesJson, link.version,
			link.body_version AS bodyVersion
		FROM point_items AS link
		JOIN item_versions AS metadata ON metadata.version = link.version
		WHERE link.point_key = ?
		ORDER BY link.ordinal
	`);
	const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
	let bodyReads = 0;
	let bodyBytes = 0;

	function readCatalog(pointId) {
		const point = pointById.get(pointId);
		if (point === undefined) {
			throw new Error(`Unknown history point: ${pointId}`);
		}
		const rows = itemsByPoint.all(point.pointKey);
		const items = rows.map(catalogItem);
		return { id: point.id, parent: point.parent, items };
	}

	function readActiveCatalog() {
		const active = activePoint.get();
		if (active === undefined) {
			throw new Error('Missing active history point');
		}
		return readCatalog(active.id);
	}

	function fetchBodyRow(pointId, itemId) {
		// SQLite authorizes reads at prepare time and can reprepare after binding parameters.
		// Keep the gate scoped to this one statement, including its first step.
		fetchingBody = true;
		try {
			const fetch = database.prepare(bodyQuery);
			return fetch.get(pointId, itemId);
		} finally {
			fetchingBody = false;
		}
	}

	function readBody(pointId, itemId) {
		if (typeof pointId !== 'string' || typeof itemId !== 'string') {
			throw new TypeError('History point and item IDs must be strings');
		}
		const row = fetchBodyRow(pointId, itemId);
		if (row === undefined) {
			throw new Error(`No body for history point ${pointId}, item ${itemId}`);
		}
		const { version, kind, payload } = row;
		const bytes = payload.byteLength;
		const text = decoder.decode(payload);
		let body = text;
		if (kind === 'chapter') {
			body = JSON.parse(text);
			if (body === null || typeof body !== 'object' || Array.isArray(body)) {
				throw new Error('Invalid chapter body');
			}
		} else if (kind !== 'note') {
			throw new Error(`Unexpected body for item kind: ${kind}`);
		}
		bodyReads++;
		bodyBytes += bytes;
		return { version, bytes, body };
	}

	return {
		readActiveCatalog,
		readCatalog,
		readBody,
		readStats: () => ({ bodyReads, bodyBytes }),
		close: () => database.close(),
	};
}

export function openSelectiveHistory(path) {
	const database = new DatabaseSync(path, { readOnly: true });
	try {
		return openReader(database);
	} catch (error) {
		database.close();
		throw error;
	}
}
