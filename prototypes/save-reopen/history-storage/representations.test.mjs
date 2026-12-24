import assert from 'node:assert/strict';
import { Buffer } from 'node:buffer';
import test from 'node:test';
import { encodeFull, encodePerItem, openHistory } from './representations.mjs';
import { createWorkload } from './workload.mjs';

function example() {
	return createWorkload({
		books: 2,
		chaptersPerBook: 3,
		paragraphsPerChapter: 4,
		editsPerBranch: 5,
	});
}

for (const [name, encode] of [
	['full', encodeFull],
	['per item', encodePerItem],
]) {
	test(`${name} restores an independent active point and all alternate history`, () => {
		const workload = example();
		const bytes = encode(workload);
		const history = openHistory(bytes);
		assert.equal(history.active, workload.active);
		assert.deepEqual(
			history.pointIds,
			workload.points.map((point) => point.id),
		);
		for (const point of workload.points) {
			const restored = history.readPoint(point.id);
			assert.deepEqual(restored, point);
			assert.notEqual(restored, point);
		}
		const original = history.readPoint(history.active);
		const alternate = history.readPoint(workload.alternate);
		assert.notDeepEqual(original.items, alternate.items);
		assert.equal(history.active, original.id);
		assert.throws(() => history.readPoint('unknown'), /Unknown history point/);
	});

	test(`${name} rejects a missing active point or invalid parent`, () => {
		const bytes = encode(example());
		const snapshot = JSON.parse(bytes.toString('utf8'));
		const unknown = { ...snapshot, active: 'unknown' };
		assert.throws(() => openHistory(Buffer.from(JSON.stringify(unknown))), /Missing active/);
		snapshot.points[1].parent = snapshot.points[1].id;
		assert.throws(() => openHistory(Buffer.from(JSON.stringify(snapshot))), /point or parent/);
	});
}

test('per-item storage writes each immutable item version once, including moves', () => {
	const workload = example();
	const bytes = encodePerItem(workload);
	const snapshot = JSON.parse(bytes.toString('utf8'));
	const root = snapshot.points[0];
	assert.equal(snapshot.versions.length, root.refs.length + snapshot.points.length - 1);
	assert.ok(bytes.length < encodeFull(workload).length);
	const history = openHistory(bytes);
	const early = history.readPoint(workload.points[0].id);
	const late = history.readPoint(workload.active);
	assert.equal(early.items[0], late.items[0]);
	const initialChapter = early.items.find((item) => item.kind === 'chapter');
	const moved = late.items.find((item) => item.id === initialChapter.id);
	assert.notEqual(moved.parentId, initialChapter.parentId);

	const active = snapshot.points.at(-1);
	active.refs[0] = snapshot.versions.length;
	assert.throws(() => openHistory(Buffer.from(JSON.stringify(snapshot))), /Missing item version/);
});
