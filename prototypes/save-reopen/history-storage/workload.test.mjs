import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createWorkload } from './workload.mjs';

const tiny = { books: 2, chaptersPerBook: 2, paragraphsPerChapter: 3, editsPerBranch: 5 };

function indexPoints(points) {
	const entries = points.map((point, index) => [point.id, index]);
	return new Map(entries);
}

function assertDeeplyFrozen(value) {
	if (value !== null && typeof value === 'object') {
		assert.ok(Object.isFrozen(value));
		for (const child of Object.values(value)) {
			assertDeeplyFrozen(child);
		}
	}
}

function assertCatalog(items, ids) {
	assert.deepEqual(
		items.map((item) => item.id),
		ids,
	);
	const entries = items.map((item) => [item.id, item]);
	const byId = new Map(entries);
	const siblingPositions = new Set();
	assert.equal(byId.size, items.length);
	for (const item of items) {
		assert.ok(Number.isInteger(item.position) && item.position >= 0);
		const key = `${item.parentId}:${item.position}`;
		assert.ok(!siblingPositions.has(key));
		siblingPositions.add(key);
		if (item.kind === 'chapter') {
			assert.equal(byId.get(item.parentId)?.kind, 'book');
			for (const id of item.references) {
				assert.equal(byId.get(id)?.kind, 'note');
			}
		}
	}
}

function firstBranchPoint(points, indexes, leaf, ancestor) {
	let point = points[indexes.get(leaf)];
	for (let distance = 1; distance <= tiny.editsPerBranch; distance++) {
		if (point.parent === ancestor) {
			assert.equal(distance, tiny.editsPerBranch);
			return point;
		}
		point = points[indexes.get(point.parent)];
	}
	assert.fail('leaf does not descend from the fork');
}

test('generates deterministic authored content and a creation-ordered history with three paths', () => {
	const workload = createWorkload(tiny);
	const replica = createWorkload(tiny);
	assert.equal(JSON.stringify(workload), JSON.stringify(replica));
	const { points, active, alternate, checkpoints } = workload;
	const root = points[0];
	const indexes = indexPoints(points);
	assert.equal(root.parent, null);
	assert.equal(indexes.size, points.length);
	const ids = root.items.map((item) => item.id);
	const parentIds = new Set();
	for (const [index, point] of points.entries()) {
		assert.equal(typeof point.id, 'string');
		if (index > 0) {
			assert.ok(indexes.get(point.parent) < index);
			parentIds.add(point.parent);
		}
		assertCatalog(point.items, ids);
	}
	const leaves = points.filter((point) => !parentIds.has(point.id));
	assert.equal(leaves.length, 3);
	assert.notEqual(active, alternate);
	assert.ok(leaves.some((point) => point.id === alternate));
	assert.equal(leaves.at(-1).id, active);
	assert.equal(points.at(-1).id, active);
	assert.equal(checkpoints[0], root.id);
	assert.equal(checkpoints.at(-1), active);
	assert.ok(checkpoints.length > 2);
	for (let index = 1; index < checkpoints.length; index++) {
		assert.ok(indexes.get(checkpoints[index - 1]) < indexes.get(checkpoints[index]));
	}
	const fork = checkpoints[1];
	assert.notEqual(fork, root.id);
	const firstSteps = leaves.map((leaf) => firstBranchPoint(points, indexes, leaf.id, fork));
	const slot = root.items.findIndex((item) => item.kind === 'chapter');
	const openingVersions = new Set(firstSteps.map((point) => JSON.stringify(point.items[slot])));
	assert.equal(openingVersions.size, 3);

	const books = root.items.filter((item) => item.kind === 'book');
	const chapters = root.items.filter((item) => item.kind === 'chapter');
	const notes = root.items.filter((item) => item.kind === 'note');
	assert.equal(books.length, tiny.books);
	assert.equal(chapters.length, tiny.books * tiny.chaptersPerBook);
	assert.equal(notes.length, 2);
	for (const book of books) {
		const children = chapters.filter((chapter) => chapter.parentId === book.id);
		assert.equal(children.length, tiny.chaptersPerBook);
	}
	for (const chapter of chapters) {
		assert.equal(chapter.content.type, 'doc');
		const blocks = chapter.content.content;
		assert.deepEqual(
			blocks.map((block) => block.type),
			['heading', 'paragraph', 'page_break', 'paragraph', 'paragraph'],
		);
		const firstParagraph = blocks[1];
		assert.ok(firstParagraph.content.some((run) => run.marks?.[0].type === 'em'));
		assert.ok(chapter.references.includes(notes[0].id));
	}
	const proseJson = JSON.stringify(chapters);
	assert.match(proseJson, /[éïëô«“—]/u);
	assert.ok(Buffer.byteLength(proseJson, 'utf8') > proseJson.length);
	assert.equal(Buffer.from(proseJson, 'utf8').toString('utf8'), proseJson);
});

test('freezes retained history and reuses unchanged items across edits, moves and forks', () => {
	const { points, checkpoints } = createWorkload(tiny);
	const indexes = indexPoints(points);
	const root = points[0];
	const fork = points[indexes.get(checkpoints[1])];
	const forkChildren = points.filter((point) => point.parent === fork.id);
	const untouchedSlot = fork.items.findLastIndex((item) => item.kind === 'chapter');
	for (const child of forkChildren) {
		assert.strictEqual(child.items[untouchedSlot], fork.items[untouchedSlot]);
	}
	const rootJson = JSON.stringify(root);
	let moves = 0;
	let chapterEdits = 0;
	let noteEdits = 0;
	for (const point of points) {
		assertDeeplyFrozen(point);
		if (point.parent === null) {
			continue;
		}
		const previous = points[indexes.get(point.parent)];
		assert.notStrictEqual(point.items, previous.items);
		const changes = [];
		for (const [index, item] of point.items.entries()) {
			const before = previous.items[index];
			if (item !== before) {
				assert.notDeepEqual(item, before);
				changes.push([before, item]);
			}
		}
		assert.equal(changes.length, 1);
		const [[before, after]] = changes;
		assert.equal(after.id, before.id);
		if (after.parentId !== before.parentId || after.position !== before.position) {
			assert.equal(after.kind, 'chapter');
			assert.notEqual(after.parentId, before.parentId);
			assert.strictEqual(after.content, before.content);
			assert.strictEqual(after.references, before.references);
			moves++;
		} else if (after.kind === 'chapter') {
			assert.notStrictEqual(after.content, before.content);
			assert.strictEqual(after.references, before.references);
			const originalBlocks = before.content.content;
			const revisedBlocks = after.content.content;
			const changedBlocks = revisedBlocks.filter((block, index) => block !== originalBlocks[index]);
			assert.equal(changedBlocks.length, 1);
			assert.equal(changedBlocks[0].type, 'paragraph');
			chapterEdits++;
		} else {
			assert.equal(after.kind, 'note');
			assert.notEqual(after.text, before.text);
			noteEdits++;
		}
	}
	assert.equal(moves, 3);
	assert.ok(chapterEdits > moves);
	assert.ok(noteEdits > 0);
	const chapter = root.items.find((item) => item.kind === 'chapter');
	const firstRun = chapter.content.content[1].content[0];
	assert.throws(() => root.items.pop(), TypeError);
	assert.throws(() => {
		chapter.parentId = null;
	}, TypeError);
	assert.throws(() => {
		firstRun.text = 'changed';
	}, TypeError);
	assert.equal(JSON.stringify(root), rootJson);
	const book = root.items.find((item) => item.kind === 'book');
	for (const point of points) {
		assert.strictEqual(point.items[0], book);
	}
});

test('bounds the generator inputs and supports one-paragraph chapters and single-edit paths', () => {
	for (const invalid of [
		{ books: 0 },
		{ chaptersPerBook: Infinity },
		{ paragraphsPerChapter: 1.5 },
		{ editsPerBranch: 1_000_000 },
	]) {
		assert.throws(() => createWorkload(invalid), RangeError);
	}
	const minimum = { books: 1, chaptersPerBook: 1, paragraphsPerChapter: 1, editsPerBranch: 1 };
	const { points, active } = createWorkload(minimum);
	assert.equal(points.length, 5);
	assert.equal(points.at(-1).id, active);
	assert.equal(points.at(-1).parent, points[1].id);
});
