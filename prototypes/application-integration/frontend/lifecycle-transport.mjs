export const MAX_BYTES = 4096;
export const MAX_GENERATION = 9223372036854775807n;
export const VARIANTS = Object.freeze([
	'l01-cancel',
	'l01-stale',
	'l01-window-control',
	'l02-lost-reply',
	'l03-fast',
	'l04-hidden',
	'l04-other-application',
	'l05-failure',
	'l05-pending',
	'l05-stall',
	'l06-front',
	'l06-native',
	'l06-destroy',
	'l10-last-window',
	'l10-fixture-quit',
]);
export const EMPTY_REPLACEMENT_HASH =
	'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855';
export const QUIT_RACE_VARIANTS = Object.freeze([
	'l09-during-create',
	'l09-before-admit',
	'l09-before-show',
	'l09-show-success',
	'l09-show-uncertain',
]);
export const REPLACEMENT_VARIANTS = Object.freeze([
	'l08-reopen-frontend',
	'l08-reopen-native',
	'l06-old-incarnation-replay',
	'l07-completion-loss',
	'l07-destroy-during-create',
	'l09-before-create',
	...QUIT_RACE_VARIANTS,
]);
const eventKinds = new Set([
	'replacement-consent',
	'replacement-consent-observed',
	'replacement-attached',
	'replacement-ready',
	'replacement-start',
	'replacement-status',
	'close-status',
	'close-recovery-observed',
	'hidden-ipc-started',
	'hidden-ipc-complete',
	'hidden-probe-observed',
	'hidden-check-released',
	'hidden-probes-ready',
	'operator-switched-application',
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
	'replacement-consent-observed',
	'replacement-ready',
	'close-status',
	'close-recovery-observed',
	'hidden-ipc-start',
	'hidden-probe-observed',
	'operator-switched-application',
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
	const keys = ['kind', 'document', 'attempt', 'generation'];
	if (value?.kind === 'close-status') {
		keys.push('state');
	}
	exactKeys(value, keys);
	tuple(value);
	requireThat(eventKinds.has(value.kind), 'Unknown event');
	if (value.kind === 'close-status') {
		const state = value.state;
		exactKeys(state, ['outcome', 'acceptedGeneration', 'host', 'drain', 'destroyed']);
		requireThat(
			['awaiting', 'cancelled', 'accepted'].includes(state.outcome),
			'Invalid close outcome',
		);
		if (state.acceptedGeneration !== null) {
			generation(state.acceptedGeneration);
		}
		requireThat(
			state.outcome === 'accepted'
				? state.acceptedGeneration === value.generation
				: state.acceptedGeneration === null,
			'Invalid accepted generation',
		);
		for (const barrier of [state.host, state.drain]) {
			requireThat(
				['not-requested', 'pending', 'complete', 'failed'].includes(barrier),
				'Invalid close barrier',
			);
		}
		requireThat(
			typeof state.destroyed === 'boolean' && value.attempt !== null,
			'Invalid close state',
		);
		Object.freeze(state);
	}
	if (
		[
			'close-recovery-observed',
			'hidden-ipc-started',
			'hidden-ipc-complete',
			'hidden-probe-observed',
			'hidden-check-released',
			'hidden-probes-ready',
			'operator-switched-application',
		].includes(value.kind)
	) {
		requireThat(value.attempt !== null, 'Accepted attempt required');
	}
	if (['replacement-attached', 'replacement-ready', 'replacement-start'].includes(value.kind)) {
		requireThat(value.generation === '0' && value.attempt === null, 'Invalid replacement tuple');
	}
	if (['replacement-consent', 'replacement-consent-observed'].includes(value.kind)) {
		requireThat(value.generation === '0' && value.attempt !== null, 'Invalid consent tuple');
	}
	if (value.kind === 'replacement-status') {
		requireThat(value.attempt !== null, 'Accepted attempt required');
	}
	return Object.freeze(value);
}
export function encodeRequest(value) {
	exactKeys(value, ['document', 'generation', 'attempt', 'operation']);
	tuple(value);
	const operation = value.operation;
	requireThat(operation && operationKinds.has(operation.kind), 'Unknown operation');
	if (operation.kind === 'replacement-consent-observed') {
		exactKeys(operation, ['kind', 'hash', 'sentinel']);
		requireThat(
			operation.hash === EMPTY_REPLACEMENT_HASH &&
				operation.sentinel === 'empty-replacement-document',
			'Exact empty replacement hash and sentinel required',
		);
		requireThat(value.generation === '0' && value.attempt !== null, 'Invalid consent tuple');
	} else if (operation.kind === 'changed') {
		exactKeys(operation, ['kind', 'hash', 'sentinel']);
		requireThat(
			hex(operation.hash, 64) && operation.sentinel === 'generated-lifecycle-text',
			'Generated hash and fixed sentinel required',
		);
	} else if (operation.kind === 'accept' || operation.kind === 'close-recovery-observed') {
		exactKeys(operation, ['kind', 'fenced']);
		requireThat(operation.fenced === true, 'Closed mutation fence required');
	} else if (operation.kind === 'hidden-probe-observed') {
		exactKeys(operation, ['kind', 'probe']);
		requireThat(operation.probe === 'timer' || operation.probe === 'ipc', 'Invalid hidden probe');
	} else {
		exactKeys(operation, ['kind']);
	}
	if (
		[
			'close-status',
			'close-recovery-observed',
			'hidden-ipc-start',
			'hidden-probe-observed',
			'operator-switched-application',
		].includes(operation.kind)
	) {
		requireThat(value.attempt !== null, 'Current attempt required');
	}
	if (operation.kind === 'replacement-ready') {
		requireThat(value.generation === '0' && value.attempt === null, 'Invalid replacement tuple');
	}
	return boundedText(JSON.stringify(value));
}
export function fixtureConfig(value, role) {
	const replacement = REPLACEMENT_VARIANTS.includes(value?.variant);
	const keys = ['document', 'variant', 'role', 'automatic'];
	if (replacement) {
		keys.push('bootstrap');
	}
	exactKeys(value, keys);
	if (replacement) {
		requireThat(
			role === 'status'
				? value.bootstrap === 'status'
				: ['initial-workspace', 'replacement-workspace'].includes(value.bootstrap),
			'Invalid bootstrap purpose',
		);
	}
	requireThat(Object.isFrozen(value), 'Frozen native configuration required');
	requireThat(role === 'workspace' || role === 'status', 'Unknown page role');
	requireThat(
		hex(value.document, 32) &&
			value.role === role &&
			(replacement || VARIANTS.includes(value.variant)),
		'Invalid native configuration',
	);
	const automatic = !['l01-window-control', 'l05-stall', 'l04-other-application'].includes(
		value.variant,
	);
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
				requireThat(
					config.variant !== 'l10-fixture-quit' || event.kind !== 'decision',
					'Fixture Quit decision document mismatch',
				);
				requireThat(
					![
						'replacement-consent',
						'replacement-consent-observed',
						'replacement-start',
						'replacement-status',
						'hidden-ipc-complete',
						'hidden-check-released',
						'hidden-probes-ready',
					].includes(event.kind),
					'Hidden continuation document mismatch',
				);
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
