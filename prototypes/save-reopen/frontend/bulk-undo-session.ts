import type { Node } from 'prosemirror-model';
import { decodeMarkedContent } from '../../../e2e/fixtures/word-processing/layout-marker-model';
import type { IncrementalCatalog, IncrementalPort } from './incremental-protocol';

type ReadPort = Pick<IncrementalPort, 'catalog' | 'body'>;
type ChapterTarget = Readonly<{
	point: number;
	itemId: string;
	title: string;
	bodyVersion: number;
}>;
type ChapterView =
	| Readonly<{ kind: 'loading'; target: ChapterTarget }>
	| Readonly<{ kind: 'ready'; target: ChapterTarget; doc: Node }>
	| Readonly<{ kind: 'error'; target: ChapterTarget; message: string }>;

function positiveId(value: number | null): value is number {
	return value !== null && Number.isSafeInteger(value) && value > 0;
}

function chapterAt(catalog: IncrementalCatalog, itemId: string): ChapterTarget {
	const item = catalog.items.find(({ id }) => id === itemId);
	if (item?.kind !== 'chapter' || !positiveId(item.bodyVersion)) {
		throw new Error(`No chapter body reference for ${itemId} at point ${catalog.point}`);
	}
	return Object.freeze({
		point: catalog.point,
		itemId,
		title: item.title,
		bodyVersion: item.bodyVersion,
	});
}

export class BulkUndoSession {
	#catalog: IncrementalCatalog;
	#view: ChapterView;
	#requestId = 0;
	#ignoredLoads = 0;
	#undoPending = false;
	#disposed = false;

	private constructor(
		private readonly port: ReadPort,
		private readonly onChange: () => void,
		catalog: IncrementalCatalog,
		target: ChapterTarget,
	) {
		this.#catalog = catalog;
		this.#view = { kind: 'loading', target };
	}

	static async open(port: ReadPort, onChange: () => void): Promise<BulkUndoSession> {
		const catalog = await port.catalog();
		if (
			!positiveId(catalog.point) ||
			!positiveId(catalog.revision) ||
			catalog.point !== catalog.savedPoint ||
			!positiveId(catalog.parent) ||
			catalog.parent >= catalog.point
		) {
			throw new Error('Bulk Undo requires a saved point with an earlier parent');
		}
		const target = chapterAt(catalog, 'chapter');
		const session = new BulkUndoSession(port, onChange, catalog, target);
		await session.#load(target);
		return session;
	}

	get current() {
		return {
			catalog: this.#catalog,
			view: this.#view,
			undoPending: this.#undoPending,
			canUndo:
				!this.#disposed && !this.#undoPending && this.#catalog.point === this.#catalog.savedPoint,
			ignoredLoads: this.#ignoredLoads,
		};
	}

	async undo(): Promise<boolean> {
		const before = this.#catalog;
		const parent = before.parent;
		if (!this.current.canUndo || parent === null) {
			return false;
		}
		this.#undoPending = true;
		this.onChange();
		let catalog: IncrementalCatalog;
		let target: ChapterTarget;
		try {
			catalog = await this.port.catalog(parent);
			if (this.#disposed) {
				return false;
			}
			if (
				catalog.point !== parent ||
				catalog.revision !== before.revision ||
				catalog.savedPoint !== before.savedPoint
			) {
				throw new Error('The saved history changed before Bulk Undo');
			}
			target = chapterAt(catalog, this.#view.target.itemId);
		} catch (cause) {
			this.#undoPending = false;
			if (this.#disposed) {
				return false;
			}
			this.onChange();
			throw cause;
		}

		this.#catalog = catalog;
		this.#undoPending = false;
		// Publish the parent and its loading target together. No old body is shown under the new outline.
		void this.#load(target);
		return true;
	}

	async selectChapter(itemId: string): Promise<boolean> {
		if (this.#disposed || this.#undoPending) {
			return false;
		}
		const target = chapterAt(this.#catalog, itemId);
		return this.#load(target);
	}

	dispose(): void {
		this.#disposed = true;
	}

	async #load(target: ChapterTarget): Promise<boolean> {
		const request = ++this.#requestId;
		this.#view = { kind: 'loading', target };
		this.onChange();
		let next: ChapterView;
		try {
			const body = await this.port.body(target.point, target.itemId);
			if (!this.#isCurrent(request)) {
				this.#discardResponse();
				return false;
			}
			if (body.version !== target.bodyVersion) {
				throw new Error('The chapter body did not match its catalog version');
			}
			const doc = decodeMarkedContent(body.text);
			next = { kind: 'ready', target, doc };
		} catch (cause) {
			if (!this.#isCurrent(request)) {
				this.#discardResponse();
				return false;
			}
			next = { kind: 'error', target, message: String(cause) };
		}
		this.#view = next;
		this.onChange();
		return next.kind === 'ready';
	}

	#isCurrent(request: number): boolean {
		return !this.#disposed && request === this.#requestId;
	}

	#discardResponse(): void {
		if (!this.#disposed) {
			this.#ignoredLoads++;
			this.onChange();
		}
	}
}
