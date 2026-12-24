import assert from 'node:assert/strict';
import { arch, platform, release } from 'node:os';
import { performance } from 'node:perf_hooks';
import { encodeFull, encodePerItem, openHistory } from './representations.mjs';
import { createWorkload } from './workload.mjs';

const samples = 5;
const switches = 2000;
const strategies = [
	{ name: 'Full project', encode: encodeFull },
	{ name: 'Per item', encode: encodePerItem },
];

function checkRoundTrip(bytes, { points, active }) {
	const reopened = openHistory(bytes);
	assert.equal(reopened.active, active);
	const ids = points.map((point) => point.id);
	assert.deepEqual(reopened.pointIds, ids);
	for (const point of points) {
		assert.deepEqual(reopened.readPoint(point.id), point);
	}
}

function measure({ encode }, workload) {
	const startSave = performance.now();
	const bytes = encode(workload);
	const prepareMs = performance.now() - startSave;

	const startOpen = performance.now();
	const opened = openHistory(bytes);
	const active = opened.readPoint(opened.active);
	const openMs = performance.now() - startOpen;
	assert.equal(active.id, workload.active);

	let itemCount = 0;
	const startSwitch = performance.now();
	for (let index = 0; index < switches; index++) {
		const id = index % 2 === 0 ? workload.alternate : opened.active;
		const point = opened.readPoint(id);
		itemCount += point.items.length;
	}
	const switchUs = ((performance.now() - startSwitch) * 1000) / switches;
	assert.ok(itemCount > 0);
	return { prepareMs, openMs, switchUs };
}

function median(values) {
	const sorted = values.toSorted((left, right) => left - right);
	return sorted[Math.floor(sorted.length / 2)];
}

function mib(bytes) {
	return (bytes / (1024 * 1024)).toFixed(3);
}

function run() {
	const workload = createWorkload();
	const { points, checkpoints } = workload;
	console.log(`Node ${process.version}; ${platform()} ${release()} ${arch()}`);
	console.log(
		`${points[0].items.length} items, ${points.length} Undo points, ${checkpoints.length} checkpoints`,
	);
	const growth = [];
	for (const active of checkpoints) {
		const index = points.findIndex((point) => point.id === active);
		assert.notEqual(index, -1);
		const prefix = { points: points.slice(0, index + 1), active };
		const full = encodeFull(prefix);
		const perItem = encodePerItem(prefix);
		checkRoundTrip(full, prefix);
		checkRoundTrip(perItem, prefix);
		growth.push({
			points: prefix.points.length,
			'full MiB': mib(full.length),
			'per item MiB': mib(perItem.length),
			'full ÷ per item': (full.length / perItem.length).toFixed(2),
		});
	}
	console.table(growth);
	console.log(
		'Both representations restored every point, parent link and active point at each checkpoint.',
	);

	const results = new Map();
	for (const strategy of strategies) {
		measure(strategy, workload);
		results.set(strategy.name, []);
	}
	for (let index = 0; index < samples; index++) {
		const order = index % 2 === 0 ? strategies : strategies.toReversed();
		for (const strategy of order) {
			const result = measure(strategy, workload);
			results.get(strategy.name).push(result);
		}
	}
	const timing = [];
	for (const [strategy, rows] of results) {
		timing.push({
			strategy,
			'prepare ms': median(rows.map((row) => row.prepareMs)).toFixed(2),
			'reopen ms': median(rows.map((row) => row.openMs)).toFixed(2),
			'switch µs': median(rows.map((row) => row.switchUs)).toFixed(3),
		});
	}
	console.log(
		`Final history: median of ${samples} samples; each switch sample averages ${switches} lookups.`,
	);
	console.table(timing);
	console.log('In-memory UTF-8 JSON only. No disk I/O, native bridge, editor layout, or paint.');
}

run();
