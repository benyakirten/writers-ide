export type Item = Readonly<{
	id: string;
	parentId: string | null;
	position: number;
	title: string;
	format: string | null;
	formatVersion: number | null;
}>;

export type Catalog = Readonly<{
	revision: number;
	items: readonly Item[];
	references: readonly Readonly<{ sourceId: string; targetId: string }>[];
}>;

export type Payload = Readonly<{ id: string; bytes: readonly number[] }>;

export type StoredSnapshot = Readonly<{
	catalog: Catalog;
	payloads: readonly Payload[];
	history?: string;
}>;

export type SaveRequest = StoredSnapshot & Readonly<{ expectedRevision: number }>;

export type SaveOptions = Readonly<{ pause: boolean; fail: boolean }>;
export type Receipt = Readonly<{ revision: number; writeMs: number }>;

interface Invoke {
	<T>(command: string, args?: Record<string, unknown>): Promise<T>;
}

declare global {
	interface Window {
		__TAURI__?: { core: { invoke: Invoke } };
		__WIDE_FIXTURE_SMOKE__?: boolean;
		__WIDE_INCREMENTAL_TRANSFER_BENCHMARK__?: boolean;
		__WIDE_PROJECT_SESSION__?: boolean;
		__WIDE_PROJECT_SESSION_PASTE__?: boolean;
		__WIDE_PROJECT_SESSION_AUTOSAVE__?: boolean;
	}
}

export async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
	const core = window.__TAURI__?.core;
	if (!core) {
		throw new Error('Open this fixture in its standalone Tauri window.');
	}
	return core.invoke<T>(command, args);
}

export const native = {
	readCatalog: () => invoke<Catalog>('read_catalog'),
	readPayload: (id: string) => invoke<Payload>('read_payload', { id }),
	readProject: () => invoke<StoredSnapshot>('read_project_snapshot'),
	save: (request: SaveRequest, options: SaveOptions) =>
		invoke<Receipt>('save_snapshot', { request, ...options }),
	status: () => invoke<{ paused: boolean }>('save_status'),
	release: () => invoke<void>('release_save'),
};

export const PROSEMIRROR_FORMAT = 'application/vnd.wide.prosemirror+json';
export const MAX_PAYLOAD_BYTES = 64 * 1024;
const MAX_ITEMS = 16;
const MAX_LABEL_LENGTH = 128;

export function checkCatalog(catalog: Catalog): void {
	const { revision, items, references } = catalog;
	if (
		!Number.isSafeInteger(revision) ||
		revision < 0 ||
		items.length > MAX_ITEMS ||
		references.length > MAX_ITEMS * 2
	) {
		throw new Error('Catalog exceeds the fixture limits.');
	}
	const byId = new Map(items.map((item) => [item.id, item]));
	if (byId.size !== items.length) {
		throw new Error('The catalog contains duplicate item IDs.');
	}
	for (const item of items) {
		if (item.title.length > MAX_LABEL_LENGTH || item.id.length > MAX_LABEL_LENGTH) {
			throw new Error('Catalog label exceeds the fixture limit.');
		}
		let parent = item.parentId;
		const seen = new Set([item.id]);
		while (parent !== null) {
			const ancestor = byId.get(parent);
			if (!ancestor || seen.has(parent)) {
				throw new Error('The catalog contains an invalid outline.');
			}
			seen.add(parent);
			parent = ancestor.parentId;
		}
	}
}

export function checkPayload(payload: Payload, id: string): void {
	if (payload.id !== id || payload.bytes.length > MAX_PAYLOAD_BYTES) {
		throw new Error('Unexpected payload ID or payload exceeds the fixture limit.');
	}
}
