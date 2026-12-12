export const MAX_BYTES = 4096;
export const MAX_GENERATION = 9223372036854775807n;
export const VARIANTS = Object.freeze([
	'l01-cancel',
	'l01-stale',
	'l01-window-control',
	'l03-fast',
	'l05-failure',
	'l05-pending',
	'l05-stall',
	'l06-front',
	'l06-native',
	'l06-destroy',
]);
const eventKinds = new Set([
	'attached',
	'ready',
	'decision',
	'cancelled',
	'cleanup',
	'consumer-complete',
	'provider-complete',
	'keep-waiting',
	'keep-waiting-observed',
	'stall-started',
	'stall-finished',
	'changed',
	'close-requested',
	'accepted',
	'cleanup-failed',
]);
const operationKinds = new Set([
	'attach',
	'ready',
	'changed',
	'close',
	'accept',
	'cancel',
	'consumer-complete',
	'provider-complete',
	'cleanup-failed',
	'stall-started',
	'stall-finished',
	'keep-waiting',
	'keep-waiting-observed',
]);
export function requireThat(condition, message) {
	if (!condition) {
		throw new Error(message);
	}
}
export function boundedText(value) {
	requireThat(typeof value === 'string', 'String required');
	requireThat(new TextEncoder().encode(value).byteLength <= MAX_BYTES, 'Exceeds 4 KiB');
	return value;
}
export function exactKeys(value, keys) {
	requireThat(
		value !== null && typeof value === 'object' && !Array.isArray(value),
		'Object required',
	);
	const actual = Object.keys(value);
	requireThat(
		actual.length === keys.length && keys.every((key) => Object.hasOwn(value, key)),
		'Unknown or missing field',
	);
}
export function generation(value) {
	requireThat(
		typeof value === 'string' && /^(0|[1-9][0-9]{0,18})$/.test(value),
		'Canonical generation required',
	);
	requireThat(BigInt(value) <= MAX_GENERATION, 'Generation overflow');
	return value;
}
function hex(value, length) {
	return typeof value === 'string' && value.length === length && /^[0-9a-f]+$/.test(value);
}
function tuple(value) {
	requireThat(hex(value.document, 32), 'Invalid document');
	requireThat(value.attempt === null || hex(value.attempt, 32), 'Invalid attempt');
	generation(value.generation);
}
// JSON.parse silently accepts duplicate keys. Scan the already syntax-checked JSON
// as well, including escaped key spellings, before trusting any frame.
export function parseStrict(raw) {
	boundedText(raw);
	const parsed = JSON.parse(raw);
	const tokens = raw.match(/"(?:[^"\\]|\\.)*"|[{}[\]:,]|[^\s{}[\]:,]+/g) ?? [];
	const stack = [];
	for (let index = 0; index < tokens.length; index++) {
		const token = tokens[index];
		if (token === '{') {
			stack.push(new Set());
		} else if (token === '[') {
			stack.push(null);
		} else if (token === '}' || token === ']') {
			stack.pop();
		} else if (token.startsWith('"') && tokens[index + 1] === ':') {
			const key = JSON.parse(token);
			const keys = stack.at(-1);
			requireThat(keys && !keys.has(key), 'Duplicate field');
			keys.add(key);
		}
	}
	return parsed;
}
export function parseEvent(raw) {
	const value = parseStrict(raw);
	exactKeys(value, ['kind', 'document', 'attempt', 'generation']);
	tuple(value);
	requireThat(eventKinds.has(value.kind), 'Unknown event');
	return Object.freeze(value);
}
export function encodeRequest(value) {
	exactKeys(value, ['document', 'generation', 'attempt', 'operation']);
	tuple(value);
	const operation = value.operation;
	requireThat(operation && operationKinds.has(operation.kind), 'Unknown operation');
	if (operation.kind === 'changed') {
		exactKeys(operation, ['kind', 'hash', 'sentinel']);
		requireThat(
			hex(operation.hash, 64) && operation.sentinel === 'generated-lifecycle-text',
			'Generated hash and fixed sentinel required',
		);
	} else if (operation.kind === 'accept') {
		exactKeys(operation, ['kind', 'fenced']);
		requireThat(operation.fenced === true, 'Closed mutation fence required');
	} else {
		exactKeys(operation, ['kind']);
	}
	return boundedText(JSON.stringify(value));
}
export function fixtureConfig(value, role) {
	exactKeys(value, ['document', 'variant', 'role', 'automatic']);
	requireThat(Object.isFrozen(value), 'Frozen native configuration required');
	requireThat(role === 'workspace' || role === 'status', 'Unknown page role');
	requireThat(
		hex(value.document, 32) && value.role === role && VARIANTS.includes(value.variant),
		'Invalid native configuration',
	);
	const automatic = !['l01-window-control', 'l05-stall'].includes(value.variant);
	requireThat(value.automatic === automatic, 'Invalid automation policy');
	return value;
}
export function createTransport({ config, invoke, Channel, onEvent, onError }) {
	let attached = false;
	const command = `lifecycle_${config.role}`;
	function receive(raw) {
		try {
			const event = parseEvent(raw);
			if (event.document !== config.document) {
				return;
			}
			Promise.resolve(onEvent(event)).catch(onError);
		} catch (error) {
			onError(error);
		}
	}
	async function send(operation, binding) {
		const raw = encodeRequest({
			document: config.document,
			generation: binding.generation,
			attempt: binding.attempt,
			operation,
		});
		if (operation.kind === 'attach') {
			requireThat(!attached, 'Attach is one-shot');
			attached = true;
		} else {
			requireThat(attached, 'Attach required before operations');
		}
		const events = new Channel();
		// Native installs only the Attach channel; other calls still carry a channel.
		if (operation.kind === 'attach') {
			events.onmessage = receive;
		}
		let response;
		try {
			response = await invoke(command, { raw, events });
		} catch (cause) {
			const error = new Error(`Native invocation rejected: ${String(cause)}`, { cause });
			error.lifecycleInvokeRejected = true;
			throw error;
		}
		const reply = parseEvent(response);
		requireThat(reply.document === config.document, 'Reply document mismatch');
		return reply;
	}
	return { send };
}
