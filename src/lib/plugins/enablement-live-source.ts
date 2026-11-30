import { captureEnablementSnapshot } from './enablement-planner-snapshot';
import {
	componentKey,
	contextKey,
	type EnablementChoiceChange,
	type EnablementContextTarget,
	type EnablementGate,
	type EnablementSnapshot,
} from './enablement-planner-model';

export type LiveWriteResult = {
	readonly status: 'saved-to-memory' | 'conflict' | 'rolled-back' | 'unknown';
};
export type LiveWriteControl = {
	readonly execution?: Promise<void>;
	readonly delivery?: Promise<void>;
	readonly outcome?: LiveWriteResult['status'];
	readonly refuse?: boolean;
};
export type LiveSourceEvent = { readonly owner: object | null; readonly replaced: boolean };
export type LiveWriteAdmission =
	| { readonly accepted: false }
	| { readonly accepted: true; readonly completion: Promise<LiveWriteResult> };

/** Explicit in-memory test source. Stamps are local fixture provenance, not native credentials. */
export class EnablementLiveSource {
	readonly caseId: string;
	#snapshot: EnablementSnapshot;
	#listener: ((event: LiveSourceEvent) => void) | null = null;
	#control: LiveWriteControl = {};
	#pending = false;
	#available = true;
	constructor(snapshot: unknown, caseId: string) {
		this.caseId = caseId;
		this.#snapshot = captureEnablementSnapshot(snapshot, caseId);
		if (this.#snapshot.windows.length || this.#snapshot.instances.length) {
			throw new Error('Source must not own live windows');
		}
	}
	read(): EnablementSnapshot {
		return this.#snapshot;
	}
	get available(): boolean {
		return this.#available;
	}
	subscribe(listener: (event: LiveSourceEvent) => void): () => void {
		if (this.#listener) {
			throw new Error('Source subscriber capacity');
		}
		this.#listener = listener;
		return () => {
			if (this.#listener === listener) {
				this.#listener = null;
			}
		};
	}
	nextWrite(control: LiveWriteControl): void {
		if (this.#pending) {
			throw new Error('Busy');
		}
		this.#control = { ...control };
	}
	#commit(value: EnablementSnapshot, owner: object | null, replaced = false): void {
		if (!Number.isSafeInteger(this.#snapshot.source.revision + 1)) {
			throw new Error('Source revision exhausted');
		}
		this.#snapshot = captureEnablementSnapshot(
			{ ...value, source: { ...value.source, revision: this.#snapshot.source.revision + 1 } },
			this.caseId,
		);
		this.#listener?.({ owner, replaced });
	}
	setPrerequisites(target: EnablementContextTarget, blockers: readonly EnablementGate[]): void {
		const key = contextKey(target);
		if (!this.#snapshot.prerequisites.some((row) => contextKey(row) === key)) {
			throw new Error('Unknown prerequisite context');
		}
		const prerequisites = this.#snapshot.prerequisites.map((row) =>
			contextKey(row) === key ? { ...row, blockers } : row,
		);
		this.#commit({ ...this.#snapshot, prerequisites }, null);
	}
	replace(): void {
		this.#available = false;
		this.#listener?.({ owner: null, replaced: true });
	}
	admit(
		expected: EnablementSnapshot['source'],
		owner: object,
		changes: readonly EnablementChoiceChange[] = [],
		policy?: EnablementSnapshot['retryPolicy'],
	): LiveWriteAdmission {
		const control = this.#control;
		this.#control = {};
		if (this.#pending || !this.#available || control.refuse) {
			return { accepted: false };
		}
		if (
			changes.length > 40 ||
			(policy !== undefined && policy !== 'automatic' && policy !== 'manual')
		) {
			throw new Error('Invalid write');
		}
		// Copy caller data before an execution barrier can yield.
		const captured = changes.map((change) => ({ ...change, component: { ...change.component } }));
		const stamp = { association: expected.association, revision: expected.revision };
		this.#pending = true;
		const execute = async (): Promise<LiveWriteResult> => {
			try {
				if (control.execution) {
					await control.execution;
				}
				let status: LiveWriteResult['status'] = control.outcome ?? 'saved-to-memory';
				const current = this.#snapshot;
				if (
					stamp.association !== current.source.association ||
					stamp.revision !== current.source.revision
				) {
					status = 'conflict';
				}
				if (!this.#available) {
					status = 'unknown';
				}
				if (status === 'saved-to-memory') {
					let applications = [...current.applications];
					let overrides = [...current.overrides];
					for (const change of captured) {
						const key = componentKey(change.component);
						if (change.projectId === null) {
							if (
								change.after === 'inherit' ||
								!applications.some((row) => componentKey(row) === key)
							) {
								throw new Error('Invalid application edit');
							}
							const choice = change.after;
							applications = applications.map((row) =>
								componentKey(row) === key ? { ...row, choice } : row,
							);
						} else {
							const target = { ...change.component, projectId: change.projectId };
							if (!overrides.some((row) => contextKey(row) === contextKey(target))) {
								throw new Error('Unknown registration');
							}
							overrides = overrides.map((row) =>
								contextKey(row) === contextKey(target) ? { ...row, choice: change.after } : row,
							);
						}
					}
					this.#commit(
						{ ...current, applications, overrides, retryPolicy: policy ?? current.retryPolicy },
						owner,
					);
				}
				if (status === 'unknown') {
					this.#available = false;
				}
				if (control.delivery) {
					await control.delivery;
				}
				return Object.freeze({ status });
			} catch {
				this.#available = false;
				return Object.freeze({ status: 'unknown' });
			} finally {
				this.#pending = false;
			}
		};
		return { accepted: true, completion: execute() };
	}
}
