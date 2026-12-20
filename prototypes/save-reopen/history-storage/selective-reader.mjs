import { performance } from 'node:perf_hooks';
import { openSelectiveHistory } from './selective-store.mjs';

function time(read) {
	const start = performance.now();
	const value = read();
	return { value, ms: performance.now() - start };
}

const [path, alternateId, chapterId] = process.argv.slice(2);
if (!path || !alternateId || !chapterId || process.argv.length !== 5) {
	throw new Error('Expected a fixture database path, alternate point ID and chapter ID');
}

const opened = time(() => openSelectiveHistory(path));
const reader = opened.value;
try {
	const activeCatalog = time(() => reader.readActiveCatalog());
	const afterStartup = reader.readStats();
	const activeChapter = time(() => reader.readBody(activeCatalog.value.id, chapterId));
	const afterActive = reader.readStats();
	const alternateCatalog = time(() => reader.readCatalog(alternateId));
	const afterAlternateCatalog = reader.readStats();
	const alternateChapter = time(() => reader.readBody(alternateId, chapterId));
	const afterAlternate = reader.readStats();

	console.log(
		JSON.stringify({
			startupMs: opened.ms + activeCatalog.ms,
			activeCatalog,
			activeChapter,
			alternateCatalog,
			alternateChapter,
			afterStartup,
			afterActive,
			afterAlternateCatalog,
			afterAlternate,
		}),
	);
} finally {
	reader.close();
}
