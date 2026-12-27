export type CommitHistoryRevision = Readonly<{ id: string; parent: string | null; title: string }>;

export type CommitHistorySnapshot = Readonly<{
	active: string;
	saved: string;
	revisions: readonly CommitHistoryRevision[];
}>;

export type CommitHistoryProps = {
	history?: CommitHistorySnapshot;
	busy: boolean;
	onVisit: (id: string) => void;
};
