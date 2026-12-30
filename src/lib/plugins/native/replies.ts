import {
	isNativeServiceError,
	type FileIndexEntry,
	type FileIndexPage,
	type FileIndexStatus,
	type NativeErrorCode,
} from '@writers-ide/plugins/native';

const smallBytes = 4 * 1024;
const statusBytes = 16 * 1024;
const pageBytes = 1024 * 1024;
const readBytes = 16 * 1024 * 1024;
const encoder = new TextEncoder();

function check(valid: boolean): asserts valid {
	if (!valid) {
		throw new TypeError('Invalid native reply');
	}
}

function field(value: object, key: string): unknown {
	const descriptor = Object.getOwnPropertyDescriptor(value, key);
	check(descriptor?.enumerable === true && Object.hasOwn(descriptor, 'value'));
	return descriptor.value;
}

function record(value: unknown, ...keys: string[]): Record<string, unknown> {
	check(typeof value === 'object' && value !== null && !Array.isArray(value));
	const prototype = Object.getPrototypeOf(value);
	check(prototype === Object.prototype || prototype === null);
	const ownKeys = Reflect.ownKeys(value);
	check(ownKeys.length === keys.length);
	const copy: Record<string, unknown> = {};
	for (const key of keys) {
		copy[key] = field(value, key);
	}
	return copy;
}

function reply(value: unknown, ...keys: string[]) {
	const message = record(value, 'v', ...keys);
	check(message.v === 1);
	return message;
}

// Only serialize reconstructed data. Never run a transport object's toJSON or getters.
function bytes(value: object, limit: number): number {
	const json = JSON.stringify(value);
	check(json.length <= limit);
	const encoded = encoder.encode(json);
	check(encoded.length <= limit);
	return encoded.length;
}

function text(value: unknown, limit: number): string {
	check(typeof value === 'string' && value.length > 0 && value.length <= limit);
	// Rust strings contain Unicode scalar values, never unpaired UTF-16 surrogates.
	check(!/[\uD800-\uDFFF]/u.test(value));
	return value;
}

function flag(value: unknown): boolean {
	check(typeof value === 'boolean');
	return value;
}

function integer(value: unknown): number | null {
	check(value === null || (typeof value === 'number' && Number.isSafeInteger(value)));
	return value;
}

export function offer(value: unknown) {
	const message = reply(value, 'attemptId', 'ticket');
	const attemptId = text(message.attemptId, smallBytes);
	const ticket = text(message.ticket, smallBytes);
	bytes({ v: 1, attemptId, ticket }, smallBytes);
	return { attemptId, ticket };
}

export function attachment(value: unknown) {
	const message = reply(value, 'result');
	const data = record(message.result, 'credential', 'projectFiles', 'externalLinks');
	const result = {
		credential: text(data.credential, smallBytes),
		projectFiles: flag(data.projectFiles),
		externalLinks: flag(data.externalLinks),
	};
	bytes({ v: 1, result }, smallBytes);
	return result;
}

export function ack(value: unknown): void {
	const message = reply(value, 'result');
	check(message.result === null);
}

function status(value: unknown): FileIndexStatus {
	const data = record(
		value,
		'revision',
		'initialized',
		'reconciling',
		'needsReconciliation',
		'lastReconciledAt',
		'lastError',
	);
	return {
		revision: text(data.revision, statusBytes),
		initialized: flag(data.initialized),
		reconciling: flag(data.reconciling),
		needsReconciliation: flag(data.needsReconciliation),
		lastReconciledAt: integer(data.lastReconciledAt),
		lastError: data.lastError === null ? null : text(data.lastError, statusBytes),
	};
}

function delivery(data: Record<string, unknown>, requestId: string): string {
	const id = text(data.requestId, 128);
	check(id === requestId && /^[1-9][0-9]*$/.test(id));
	const deliveryId = text(data.deliveryId, 32);
	check(/^[0-9a-f]{32}$/.test(deliveryId));
	return deliveryId;
}

export function notice(value: unknown, requestId: string): string {
	const message = reply(value, 'requestId', 'deliveryId');
	return delivery(message, requestId);
}

export function taken(value: unknown, requestId: string, deliveryId: string): FileIndexStatus {
	const message = reply(value, 'result');
	const data = record(message.result, 'requestId', 'deliveryId', 'status');
	const id = delivery(data, requestId);
	check(id === deliveryId);
	const snapshot = status(data.status);
	bytes({ v: 1, result: { requestId, deliveryId, status: snapshot } }, statusBytes);
	return snapshot;
}

function entry(value: unknown, remaining: number): FileIndexEntry {
	const data = record(value, 'path', 'kind', 'sizeBytes', 'modifiedAt');
	const path = text(data.path, remaining);
	check(!path.includes('\\') && !path.includes('\0') && !/^[a-z]:/i.test(path));
	check(!/(?:^|\/)\.{0,2}(?:\/|$)/.test(path));
	const kind = data.kind;
	check(kind === 'file' || kind === 'directory' || kind === 'unsupported');
	const sizeBytes = integer(data.sizeBytes);
	const modifiedAt = integer(data.modifiedAt);
	check(sizeBytes === null || (kind === 'file' && sizeBytes >= 0));
	check(kind !== 'unsupported' || modifiedAt === null);
	return { path, kind, sizeBytes, modifiedAt };
}

export function page(value: unknown): FileIndexPage {
	const message = reply(value, 'result');
	const data = record(message.result, 'entries', 'status', 'nextToken');
	const rows = data.entries;
	check(Array.isArray(rows) && Object.getPrototypeOf(rows) === Array.prototype);
	const count = rows.length;
	check(Number.isSafeInteger(count) && count >= 0 && count <= 256);
	const keys = Reflect.ownKeys(rows);
	check(keys.length === count + 1);
	const snapshot = status(data.status);
	bytes(snapshot, statusBytes);
	const nextToken = data.nextToken === null ? null : text(data.nextToken, pageBytes);
	const entries: FileIndexEntry[] = [];
	const result = { entries, status: snapshot, nextToken };
	// Count the empty array in the envelope, then charge each row and separator before continuing.
	const overhead = bytes({ v: 1, result }, pageBytes);
	let remaining = pageBytes - overhead;
	for (let index = 0; index < count; index++) {
		if (index > 0) {
			remaining--;
		}
		const row = entry(field(rows, String(index)), remaining);
		remaining -= bytes(row, remaining);
		entries.push(row);
	}
	return result;
}

export function read(value: unknown): Uint8Array {
	check(value instanceof ArrayBuffer);
	// Use the intrinsic getter to brand-check and measure even if byteLength is shadowed.
	const length = Reflect.get(ArrayBuffer.prototype, 'byteLength', value);
	check(length <= readBytes);
	const view = new Uint8Array(value);
	return new Uint8Array(view);
}

export function rejection(value: unknown): NativeErrorCode {
	const message = reply(value, 'code');
	const code = text(message.code, smallBytes);
	const error = Object.assign(new Error(), { code });
	check(isNativeServiceError(error));
	return error.code;
}
