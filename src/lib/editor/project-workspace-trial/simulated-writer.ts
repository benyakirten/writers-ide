import type { Node } from 'prosemirror-model';

export type DraftSnapshot = Readonly<{ revision: number; doc: Node }>;
type Outcome = 'completed' | 'failed' | 'cancelled';
type WriteResult =
	| { outcome: 'completed'; snapshot: DraftSnapshot }
	| { outcome: 'failed' | 'cancelled' };

export function startSimulatedWrite(snapshot: DraftSnapshot) {
	const { promise, resolve } = Promise.withResolvers<Outcome>();
	const result = promise.then((outcome): WriteResult => {
		if (outcome === 'completed') {
			return { outcome, snapshot };
		}
		return { outcome };
	});
	return { revision: snapshot.revision, finish: resolve, result };
}
