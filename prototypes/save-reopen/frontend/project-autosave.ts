const idleMs = 1000;
const maxWaitMs = 5000;

type SaveState = Readonly<{
	revision: number;
	coveredRevision: number;
	needsRetry: boolean;
}>;

export class ProjectAutosave {
	#observedRevision: number | undefined;
	#firstUncoveredAt: number | undefined;
	#timer: ReturnType<typeof setTimeout> | undefined;
	#disposed = false;

	constructor(private readonly requestSave: () => void) {}

	observe({ revision, coveredRevision, needsRetry }: SaveState): void {
		if (this.#disposed) {
			return;
		}
		if (needsRetry || revision <= coveredRevision) {
			this.#observedRevision = undefined;
			this.#clearWait();
			return;
		}
		if (revision === this.#observedRevision) {
			return;
		}
		this.#observedRevision = revision;
		const now = performance.now();
		this.#firstUncoveredAt ??= now;
		const remaining = maxWaitMs - (now - this.#firstUncoveredAt);
		clearTimeout(this.#timer);
		this.#timer = setTimeout(
			() => {
				this.#clearWait();
				this.requestSave();
			},
			Math.max(0, Math.min(idleMs, remaining)),
		);
	}

	dispose(): void {
		this.#disposed = true;
		this.#clearWait();
	}

	#clearWait(): void {
		clearTimeout(this.#timer);
		this.#timer = undefined;
		this.#firstUncoveredAt = undefined;
	}
}
