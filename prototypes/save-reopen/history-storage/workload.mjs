const limits = {
	books: 3,
	chaptersPerBook: 24,
	paragraphsPerChapter: 24,
	editsPerBranch: 18,
};

const bookTitles = ['The Salt Road', 'A Lantern for Vesper', 'The Unmapped Shore'];
const people = ['Inés', 'Maël', 'Noor', 'Sofía', 'Téo', 'Aïcha', 'Ren'];
const places = [
	'the shuttered ferry office',
	'the arcade beneath the Hôtel du Port',
	'the path along the old seawall',
	'the steps behind the glasshouse',
	'the café at the end of the quay',
	'the courtyard of the abandoned observatory',
	'the narrow bridge over the millrace',
];
const details = [
	'rain was ticking against the copper awnings',
	'the tide had left a fringe of pale weed on the stones',
	'someone was playing a waltz on an upright piano',
	'wind from the estuary smelled of oranges and coal smoke',
	'a loose shutter knocked twice and fell still',
	'swallows wheeled in the last blue light',
	'a lamplighter was making his rounds without a ladder',
];
const objects = [
	'a paper key folded into the map',
	'a silver button with a chipped rim',
	'a ferry ticket dated for the wrong year',
	'a receipt from a shop that no longer existed',
	'a strip of blue ribbon threaded through a brass ring',
	'a letter still sealed with green wax',
	'a photograph with the names scratched out',
];
const lines = [
	'« On verra demain. »',
	'“The bell hasn’t rung for us yet.”',
	'“Leave the window open a little.”',
	'“That’s not the name she gave me.”',
	'“No one keeps a boat there in winter.”',
	'“You can tell me on the way.”',
	'“Listen — there it is again.”',
];
const endings = [
	'The road back would be under water by dawn, but the ferryman had promised to wait until the last light went out.',
	'Across the water a kitchen window went dark. It was the only sign that anyone on the other shore had heard them.',
	'The clock above the bakery was running slow again. There was still time to cross the square before the shop closed.',
	'Beyond the wall the sea kept its own time, and the thin line of wet sand was already narrowing toward the steps.',
	'A light moved behind the curtains upstairs. Whoever lived there still hadn’t learned which boards creaked on the landing.',
	'There would be bread and coffee at the station, if the woman with the yellow bicycle had kept her promise.',
	'From the quay the hills looked close enough to walk to. In daylight it would take them the better part of a morning.',
];
const revisions = [
	'For a moment the whole room smelled of wet wool.',
	'By then the ferry had already slipped its mooring.',
	'This time the light in the upstairs room stayed on.',
	'She waited for an answer, but the steps outside were empty.',
];
const mapRevisions = [
	'Check which stairs are still above water after the evening bell.',
	'Mark the ferryman’s berth on the north side of the quay.',
	'Put the abandoned boathouse beyond the glasshouse.',
	'Leave space on the map for the path behind the café.',
];

// Only descend into new payloads. Previously frozen nodes already have frozen children.
function freezeNew(value) {
	if (value !== null && typeof value === 'object' && !Object.isFrozen(value)) {
		for (const child of Object.values(value)) {
			freezeNew(child);
		}
		Object.freeze(value);
	}
	return value;
}

function makeSampler() {
	let seed = 0x6a09e667;
	return function sample(values) {
		seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
		const index = Math.floor((seed / 0x100000000) * values.length);
		return values[index];
	};
}

function makeParagraph(sample, index) {
	const person = sample(people);
	const place = sample(places);
	const detail = sample(details);
	const object = sample(objects);
	const line = sample(lines);
	const ending = sample(endings);
	const prose = `By the time ${person} reached ${place}, ${detail}. Inside, ${object} lay beside the empty cup. ${person} drew the door to but left it unlatched. `;
	if (index % 4 === 0) {
		const marks = [{ type: index % 8 === 0 ? 'em' : 'strong' }];
		return {
			type: 'paragraph',
			content: [
				{ type: 'text', text: prose },
				{ type: 'text', text: line, marks },
				{ type: 'text', text: ` ${ending}` },
			],
		};
	}
	return { type: 'paragraph', content: [{ type: 'text', text: `${prose}${line} ${ending}` }] };
}

function makeChapterContent(sample, title, paragraphCount) {
	const blocks = [
		{ type: 'heading', attrs: { level: 1 }, content: [{ type: 'text', text: title }] },
	];
	const breakIndex = Math.floor(paragraphCount / 2);
	for (let index = 0; index < paragraphCount; index++) {
		if (index === breakIndex) {
			blocks.push({ type: 'page_break' });
		}
		blocks.push(makeParagraph(sample, index));
	}
	return { type: 'doc', content: blocks };
}

function makeInitialItems(books, chaptersPerBook, paragraphsPerChapter) {
	const items = [];
	const bookIds = [];
	const chapterSlots = [];
	const sample = makeSampler();
	for (let index = 0; index < books; index++) {
		const id = `book-${index + 1}`;
		bookIds.push(id);
		items.push({ id, parentId: null, position: index, kind: 'book', title: bookTitles[index] });
	}
	const mapSlot = items.length;
	items.push(
		{
			id: 'note-map',
			parentId: null,
			position: books,
			kind: 'note',
			title: 'Map of Saint-Clément',
			text: 'At the lowest tide, Inés can cross from the café to the old quay on foot.',
		},
		{
			id: 'note-ledger',
			parentId: bookIds[0],
			position: chaptersPerBook,
			kind: 'note',
			title: 'Ferry ledger',
			text: 'Maël buys a return ticket on Thursday. Keep the dated stub for the last scene.',
		},
	);
	for (const bookId of bookIds) {
		for (let index = 0; index < chaptersPerBook; index++) {
			const title = `Chapter ${index + 1}: ${sample(places)}`;
			const content = makeChapterContent(sample, title, paragraphsPerChapter);
			const references = index % 3 === 0 ? ['note-map', 'note-ledger'] : ['note-map'];
			chapterSlots.push(items.length);
			items.push({
				id: `${bookId}-chapter-${index + 1}`,
				parentId: bookId,
				position: index,
				kind: 'chapter',
				title,
				content,
				references,
			});
		}
	}
	return { items: freezeNew(items), bookIds, chapterSlots, mapSlot };
}

function reviseChapter(chapter, paragraphIndex, paragraphCount, sentence) {
	const breakOffset = paragraphIndex >= Math.floor(paragraphCount / 2) ? 1 : 0;
	const blockIndex = 1 + paragraphIndex + breakOffset;
	const blocks = chapter.content.content.slice();
	const paragraph = blocks[blockIndex];
	const runs = paragraph.content.slice();
	const lastIndex = runs.length - 1;
	const last = runs[lastIndex];
	runs[lastIndex] = { ...last, text: `${last.text} ${sentence}` };
	blocks[blockIndex] = { ...paragraph, content: runs };
	return { ...chapter, content: { ...chapter.content, content: blocks } };
}

function moveChapter(items, { bookIds, chapterSlots }) {
	const slot = chapterSlots[0];
	const item = items[slot];
	const parentId = bookIds[1] ?? bookIds[0];
	let position = 0;
	for (const sibling of items) {
		if (sibling.parentId === parentId) {
			position = Math.max(position, sibling.position + 1);
		}
	}
	items[slot] = freezeNew({ ...item, parentId, position });
}

function editItems(previous, layout, paragraphCount, branch, step, moveStep) {
	// Slots are independent of sibling order. A move changes metadata, not array order.
	const items = previous.slice();
	const { chapterSlots, mapSlot } = layout;
	if (step === moveStep) {
		moveChapter(items, layout);
	} else if (step % 7 === 4) {
		const note = items[mapSlot];
		const text = `${note.text} ${mapRevisions[branch]}`;
		items[mapSlot] = freezeNew({ ...note, text });
	} else {
		// All paths revise the same opening paragraph at the fork, then spread across chapters.
		const index = step === 0 ? 0 : (step * 13 + branch * 7) % chapterSlots.length;
		const slot = chapterSlots[index];
		const paragraphIndex = (step * 5) % paragraphCount;
		const chapter = reviseChapter(items[slot], paragraphIndex, paragraphCount, revisions[branch]);
		items[slot] = freezeNew(chapter);
	}
	return Object.freeze(items);
}

export function createWorkload({
	books = limits.books,
	chaptersPerBook = limits.chaptersPerBook,
	paragraphsPerChapter = limits.paragraphsPerChapter,
	editsPerBranch = limits.editsPerBranch,
} = {}) {
	const options = { books, chaptersPerBook, paragraphsPerChapter, editsPerBranch };
	for (const [name, value] of Object.entries(options)) {
		const max = limits[name];
		if (!Number.isInteger(value) || value < 1 || value > max) {
			throw new RangeError(`${name} must be an integer from 1 to ${max}`);
		}
	}

	const layout = makeInitialItems(books, chaptersPerBook, paragraphsPerChapter);
	const points = [];
	function addPoint(parent, items) {
		const point = Object.freeze({ id: `point-${points.length}`, parent, items });
		points.push(point);
		return point;
	}
	function addPath(start, branch, length, moveStep) {
		let head = start;
		for (let step = 0; step < length; step++) {
			const items = editItems(head.items, layout, paragraphsPerChapter, branch, step, moveStep);
			head = addPoint(head.id, items);
		}
		return head;
	}

	const root = addPoint(null, layout.items);
	const trunkLength = Math.ceil(editsPerBranch / 3);
	const fork = addPath(root, 0, trunkLength, -1);
	const moveStep = editsPerBranch > 1 ? Math.floor(editsPerBranch / 2) : -1;
	const other = addPath(fork, 1, editsPerBranch, moveStep);
	const alternate = addPath(fork, 2, editsPerBranch, moveStep);
	const active = addPath(fork, 3, editsPerBranch, moveStep);
	const checkpoints = [root.id, fork.id, other.id, alternate.id, active.id];
	return Object.freeze({
		points: Object.freeze(points),
		active: active.id,
		alternate: alternate.id,
		checkpoints: Object.freeze(checkpoints),
	});
}
