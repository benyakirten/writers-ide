export class EditorMutationGate {
	private cutoff = false;
	private depth = 0;
	private listeners = new Set<() => void>();
	private idleWaiters = new Set<() => void>();
	private failed = false;
	private failure: unknown;

	get confirmed(): boolean {
		return this.cutoff;
	}

	confirm(): void {
		if (this.cutoff) {
			return;
		}
		this.cutoff = true;
		const listeners = [...this.listeners];
		this.listeners.clear();
		for (const listener of listeners) {
			this.notify(listener);
		}
	}

	admit(): (() => void) | null {
		if (this.cutoff) {
			return null;
		}
		return this.track();
	}

	track(): () => void {
		this.depth++;
		let exited = false;
		return () => {
			if (exited) {
				return;
			}
			exited = true;
			this.depth--;
			if (this.depth === 0) {
				const waiters = [...this.idleWaiters];
				this.idleWaiters.clear();
				for (const resolve of waiters) {
					resolve();
				}
			}
		};
	}

	whenIdle(): Promise<void> {
		if (this.depth === 0) {
			return Promise.resolve();
		}
		return new Promise((resolve) => this.idleWaiters.add(resolve));
	}

	subscribe(listener: () => void): () => void {
		if (this.cutoff) {
			this.notify(listener);
			return () => {};
		}
		this.listeners.add(listener);
		return () => {
			this.listeners.delete(listener);
		};
	}

	fail(error: unknown): void {
		if (!this.failed) {
			this.failed = true;
			this.failure = error;
		}
	}

	assertHealthy(): void {
		if (this.failed) {
			throw this.failure;
		}
	}

	private notify(listener: () => void): void {
		try {
			listener();
		} catch (error) {
			this.fail(error);
		}
	}
}

export const editorMutationGate = new EditorMutationGate();
