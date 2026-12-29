import type { CommitHistoryRevision } from './commit-history';

type RevisionLink = Pick<CommitHistoryRevision, 'id' | 'parent'>;
type GraphRow<T extends RevisionLink> = {
	revision: T;
	lane: number;
	paths: readonly string[];
};

export function laneX(lane: number): number {
	return 7 + lane * 14;
}

/** Descendants appear before their parents. Open lines carry parent IDs to later rows. */
export type HistoryGraph<T extends RevisionLink> = { rows: GraphRow<T>[]; width: number };

export function* buildCommitHistoryGraph<T extends RevisionLink>(
	revisions: readonly T[],
): Generator<void, HistoryGraph<T>> {
	const ordered = revisions.toSorted((left, right) => left.id.localeCompare(right.id));
	const remaining = new Map(ordered.map((revision) => [revision.id, revision]));
	const childrenLeft = new Map<string, number>();
	for (const { parent } of revisions) {
		if (parent && remaining.has(parent)) {
			childrenLeft.set(parent, (childrenLeft.get(parent) ?? 0) + 1);
		}
	}
	const rows: GraphRow<T>[] = [];
	let lanes: string[] = [];
	let laneCount = 1;
	function ready(id: string): boolean {
		return remaining.has(id) && !childrenLeft.get(id);
	}
	while (remaining.size) {
		const id = lanes.find(ready) ?? [...remaining.keys()].find(ready);
		if (!id) {
			break;
		}
		const revision = remaining.get(id)!;
		remaining.delete(id);
		const existing = lanes.indexOf(id);
		const lane = existing === -1 ? lanes.length : existing;
		laneCount = Math.max(laneCount, lane + 1);

		const parent = revision.parent;
		const nextLanes = [...lanes];
		if (parent && remaining.has(parent)) {
			childrenLeft.set(parent, childrenLeft.get(parent)! - 1);
			if (!lanes.includes(parent)) {
				nextLanes.splice(lane, existing === -1 ? 0 : 1, parent);
			} else if (existing !== -1) {
				nextLanes.splice(lane, 1);
			}
		} else if (existing !== -1) {
			nextLanes.splice(lane, 1);
		}

		const paths = lanes.map((pending, index) => {
			const x = laneX(index);
			if (pending === id) {
				return `M ${x} 0 V 10`;
			}
			const nextX = laneX(nextLanes.indexOf(pending));
			return `M ${x} 0 V 10 L ${nextX} 20`;
		});
		const parentLane = parent ? nextLanes.indexOf(parent) : -1;
		if (parentLane !== -1) {
			paths.push(`M ${laneX(lane)} 10 L ${laneX(parentLane)} 20`);
		}
		rows.push({ revision, lane, paths });
		lanes = nextLanes;
		yield;
	}
	return { rows, width: laneCount * 14 };
}

export function commitHistoryGraph<T extends RevisionLink>(
	revisions: readonly T[],
): HistoryGraph<T> {
	const build = buildCommitHistoryGraph(revisions);
	let step = build.next();
	while (!step.done) {
		step = build.next();
	}
	return step.value;
}
