import type {
	EnablementChoiceChange,
	EnablementSnapshot,
	PlanningSnapshot,
} from './enablement-planner-model';

export type LiveWriteResult = {
	readonly status: 'saved-to-memory' | 'conflict' | 'rolled-back' | 'unknown';
};
export type LiveSourceEvent = { readonly owner: object | null; readonly replaced: boolean };
export type LiveWriteAdmission =
	| { readonly accepted: false }
	| { readonly accepted: true; readonly completion: Promise<LiveWriteResult> };

/** Trusted source adapter. Admission atomically compares the stamp and every old choice.
 * Accepted writes notify with the supplied owner token. Replacement closes admission.
 * The source owns intent only; the coordinator supplies windows and runtime facts.
 */
export interface EnablementSource<Snapshot extends PlanningSnapshot = EnablementSnapshot> {
	readonly available: boolean;
	readonly caseId?: string;
	read(): Snapshot;
	subscribe(listener: (event: LiveSourceEvent) => void): () => void;
	admit(
		expected: EnablementSnapshot['source'],
		owner: object,
		changes?: readonly EnablementChoiceChange[],
		policy?: EnablementSnapshot['retryPolicy'],
	): LiveWriteAdmission;
}
