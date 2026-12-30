export type CommitHistoryRevision = Readonly<{ id: string; parent: string | null; title: string }>;

export type CommitHistorySnapshot = Readonly<{
	active: string;
	saved: string;
	revisions: readonly CommitHistoryRevision[];
}>;

export interface CommitHistoryAccess {
	read(): { history?: CommitHistorySnapshot; busy: boolean };
	visit(id: string): void;
}

export type CommitHistoryProps = { access: CommitHistoryAccess };
