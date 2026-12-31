import { chapterLimit, check, encoder, fields, id, outlineLimit, type Mode } from './wire';

// JSON.parse checks grammar but silently overwrites duplicate keys. Scan only structural
// tokens and string boundaries, without copying large text runs or interpreting their contents.
function uniqueKeys(json: string) {
	const stack: (Set<string> | null)[] = [];
	const tokens = /[{}[\]"\\]/g;
	let start = -1;
	for (;;) {
		const match = tokens.exec(json);
		if (!match) {
			break;
		}
		const token = match[0];
		if (start >= 0) {
			if (token === '\\') {
				tokens.lastIndex++;
			} else if (token === '"') {
				let next = tokens.lastIndex;
				while (/\s/.test(json.charAt(next))) {
					next++;
				}
				if (json[next] === ':') {
					const keys = stack.at(-1);
					const key = JSON.parse(json.slice(start, tokens.lastIndex));
					check(!!keys && !keys.has(key));
					keys!.add(key);
				}
				start = -1;
			}
		} else if (token === '"') {
			start = match.index;
		} else if (token === '{' || token === '[') {
			check(stack.length < 5);
			stack.push(token === '{' ? new Set() : null);
		} else {
			stack.pop();
		}
	}
}

function binary(value: unknown, limit: number) {
	check(value instanceof ArrayBuffer);
	const bytes = new Uint8Array(value);
	check(bytes.length <= limit);
	const json = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
	uniqueKeys(json);
	const reply = fields(JSON.parse(json), 'v', 'result');
	check(reply.v === 1);
	return reply.result;
}

function text(value: unknown) {
	check(typeof value === 'string' && value.length > 0 && !/[\uD800-\uDFFF]/u.test(value));
	return value;
}

function title(value: unknown) {
	const name = text(value);
	check(name.trim().length > 0 && !/\p{Cc}/u.test(name));
	const bytes = encoder.encode(name);
	check(bytes.length <= 1024);
	return name;
}

export function description(
	value: unknown,
	freshness: Mode,
	remember: (snapshotId: string) => void,
) {
	const result = binary(value, outlineLimit);
	const data = fields(result, 'snapshotId', 'freshness', 'version', 'title', 'chapters');
	remember(id(data.snapshotId));
	check(data.freshness === freshness);
	check(Array.isArray(data.chapters) && data.chapters.length > 0 && data.chapters.length <= 10000);
	const seen = new Set<string>();
	const chapters = data.chapters.map((entry) => {
		const item = fields(entry, 'id', 'title', 'contentVersion');
		const key = id(item.id);
		check(!seen.has(key));
		seen.add(key);
		return Object.freeze({
			id: key,
			title: title(item.title),
			contentVersion: text(item.contentVersion),
		});
	});
	return {
		freshness,
		version: text(data.version),
		title: title(data.title),
		chapters: Object.freeze(chapters),
	};
}

function run(value: unknown) {
	const item = fields(value, 'text', 'bold', 'italic');
	check(typeof item.bold === 'boolean' && typeof item.italic === 'boolean');
	return { text: text(item.text), bold: item.bold, italic: item.italic };
}

function block(value: unknown) {
	check(
		typeof value === 'object' && value !== null && Object.hasOwn(value, 'kind') && 'kind' in value,
	);
	if (value.kind === 'pageBreak') {
		fields(value, 'kind');
		return { kind: 'pageBreak' as const };
	}
	const heading = value.kind === 'heading';
	const item = heading ? fields(value, 'kind', 'runs', 'level') : fields(value, 'kind', 'runs');
	check(Array.isArray(item.runs));
	const runs = item.runs.map(run);
	if (heading) {
		const level = item.level;
		check(typeof level === 'number' && Number.isInteger(level) && level >= 1 && level <= 6);
		return { kind: 'heading' as const, level, runs };
	}
	check(item.kind === 'paragraph');
	return { kind: 'paragraph' as const, runs };
}

export function blocks(value: unknown) {
	const result = binary(value, chapterLimit);
	check(Array.isArray(result) && result.length > 0);
	return result.map(block);
}
