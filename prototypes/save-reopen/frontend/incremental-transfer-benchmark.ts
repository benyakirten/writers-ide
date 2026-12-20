import { invoke } from './protocol';

const warmupRounds = 2;
const recordedRounds = 7;
const reportByteLimit = 16 * 1024;
const variants = [
	{ id: 'control', kind: 'control' },
	{ id: 'small-json', kind: 'json', size: 'small' },
	{ id: 'small-raw', kind: 'raw', size: 'small' },
	{ id: 'large-json', kind: 'json', size: 'large' },
	{ id: 'large-raw', kind: 'raw', size: 'large' },
] as const;

type Size = 'small' | 'large';
type Variant = (typeof variants)[number];
type Control = { smallBytes: number; largeBytes: number };
type Body = { version: number; text: string; readMs: number };
type Reference = Body & { utf8TextBytes: number };
type Timing = { invokeMs: number; textReadyMs?: number; decodeMs?: number };
type Sample = Timing & { variant: Variant['id']; round: number };
type Core = NonNullable<Window['__TAURI__']>['core'];

function nextFrame(): Promise<void> {
	return new Promise((resolve) => requestAnimationFrame(() => resolve()));
}

function verifyJson(body: Body, size: Size, utf8TextBytes: number, encoder: TextEncoder): void {
	if (typeof body?.text !== 'string' || !Number.isSafeInteger(body.version) || body.readMs !== 0) {
		throw new Error(`Invalid ${size} JSON response envelope.`);
	}
	const bytes = encoder.encode(body.text).byteLength;
	if (bytes !== utf8TextBytes) {
		throw new Error(`Expected ${utf8TextBytes} UTF-8 text bytes in ${size} JSON, got ${bytes}.`);
	}
}

async function loadReference(core: Core, size: Size, utf8TextBytes: number, encoder: TextEncoder) {
	const body = await core.invoke<Body>('transfer_benchmark_json', { size });
	verifyJson(body, size, utf8TextBytes, encoder);
	return { ...body, utf8TextBytes };
}

async function measureVariant(
	core: Core,
	variant: Variant,
	references: Record<Size, Reference>,
	encoder: TextEncoder,
	decoder: TextDecoder,
): Promise<Timing> {
	if (variant.kind === 'control') {
		const start = performance.now();
		const result = await core.invoke<Control>('transfer_benchmark_control');
		const invokeMs = performance.now() - start;
		if (
			result?.smallBytes !== references.small.utf8TextBytes ||
			result.largeBytes !== references.large.utf8TextBytes
		) {
			throw new Error('Control response did not match the startup UTF-8 byte counts.');
		}
		return { invokeMs };
	}

	const { size } = variant;
	const expected = references[size];
	const args = { size };
	if (variant.kind === 'json') {
		const start = performance.now();
		const body = await core.invoke<Body>('transfer_benchmark_json', args);
		const received = performance.now();
		const text = body.text;
		const ready = performance.now();
		verifyJson(body, size, expected.utf8TextBytes, encoder);
		if (text !== expected.text || body.version !== expected.version) {
			throw new Error(`${size} JSON response did not match the startup reference.`);
		}
		return { invokeMs: received - start, textReadyMs: ready - start };
	}

	const start = performance.now();
	const buffer = await core.invoke<unknown>('transfer_benchmark_raw', args);
	const received = performance.now();
	if (!(buffer instanceof ArrayBuffer)) {
		throw new Error(`Expected an ArrayBuffer for the ${size} raw response.`);
	}
	const decodeStart = performance.now();
	const text = decoder.decode(buffer);
	const ready = performance.now();
	if (buffer.byteLength !== expected.utf8TextBytes || text !== expected.text) {
		throw new Error(`${size} raw response did not match the startup UTF-8 reference.`);
	}
	return { invokeMs: received - start, textReadyMs: ready - start, decodeMs: ready - decodeStart };
}

function summarize(values: number[]) {
	const sorted = values.toSorted((a, b) => a - b);
	return { min: sorted[0], median: sorted[Math.floor(sorted.length / 2)], max: sorted.at(-1) };
}

function summarizeVariant(
	variant: Variant,
	samples: Sample[],
	references: Record<Size, Reference>,
) {
	const matches = samples.filter((sample) => sample.variant === variant.id);
	const invokeMs = matches.map((sample) => sample.invokeMs);
	const textReadyMs = matches.flatMap((sample) => sample.textReadyMs ?? []);
	const decodeMs = matches.flatMap((sample) => sample.decodeMs ?? []);
	return {
		variant: variant.id,
		utf8TextBytes: variant.kind === 'control' ? null : references[variant.size].utf8TextBytes,
		invokeMs: summarize(invokeMs),
		textReadyMs: textReadyMs.length ? summarize(textReadyMs) : undefined,
		decodeMs: decodeMs.length ? summarize(decodeMs) : undefined,
	};
}

async function measure() {
	const core = window.__TAURI__?.core;
	if (!core) {
		throw new Error('Open this benchmark in its standalone Tauri window.');
	}
	const encoder = new TextEncoder();
	const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
	const counts = await core.invoke<Control>('transfer_benchmark_control');
	if (
		!Number.isSafeInteger(counts?.smallBytes) ||
		!Number.isSafeInteger(counts.largeBytes) ||
		counts.smallBytes <= 0 ||
		counts.largeBytes <= counts.smallBytes
	) {
		throw new Error('Invalid startup control UTF-8 byte counts.');
	}
	const small = await loadReference(core, 'small', counts.smallBytes, encoder);
	const large = await loadReference(core, 'large', counts.largeBytes, encoder);
	const references = { small, large };
	await nextFrame();
	await nextFrame();

	const samples: Sample[] = [];
	for (let round = 0; round < warmupRounds + recordedRounds; round++) {
		for (let offset = 0; offset < variants.length; offset++) {
			const variant = variants[(round + offset) % variants.length];
			const timing = await measureVariant(core, variant, references, encoder, decoder);
			if (round >= warmupRounds) {
				samples.push({ round: round - warmupRounds + 1, variant: variant.id, ...timing });
			}
		}
	}
	const summaries = variants.map((variant) => summarizeVariant(variant, samples, references));
	return { warmupRounds, recordedRounds, samples, summaries };
}

export async function runIncrementalTransferBenchmark(): Promise<void> {
	const target = document.querySelector('main');
	if (!target) {
		throw new Error('Missing fixture mount');
	}
	const heading = document.createElement('h1');
	heading.textContent = 'Tauri response benchmark';
	const status = document.createElement('p');
	status.setAttribute('role', 'status');
	status.textContent = 'Measuring cached responses…';
	target.replaceChildren(heading, status);

	let error: string | null = null;
	let measurements: string | null = null;
	try {
		const report = await measure();
		const json = JSON.stringify(report);
		const reportBytes = new TextEncoder().encode(json).byteLength;
		if (reportBytes > reportByteLimit) {
			throw new Error('Transfer benchmark report exceeded the finish_smoke byte limit.');
		}
		measurements = json;
		status.textContent = 'Transfer benchmark complete.';
	} catch (cause) {
		error = String(cause);
		status.textContent = error;
	}
	if (window.__WIDE_FIXTURE_SMOKE__) {
		await invoke('finish_smoke', { error, measurements });
	}
}
