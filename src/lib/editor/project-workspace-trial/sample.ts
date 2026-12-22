export const sampleProject = {
	series: 'Harbor series',
	book: 'Book One',
	chapter: 'Chapter Five',
	blocks: [
		{ kind: 'heading', text: 'Harbor approach' },
		{ kind: 'paragraph', text: 'The harbor lights came into view just before dawn.' },
		{ kind: 'page-break' },
		{ kind: 'paragraph', text: 'The next passage starts here.' },
	],
} as const;

export const sampleChapterSix = {
	title: 'Chapter Six',
	heading: 'At the quay',
	paragraph: 'The crew tied up before breakfast.',
} as const;

export type ChapterId = 'chapter-five' | 'chapter-six';
export type ChapterOrder = readonly [ChapterId, ChapterId];
export const originalOrder: ChapterOrder = ['chapter-five', 'chapter-six'];
export const movedOrder: ChapterOrder = ['chapter-six', 'chapter-five'];
