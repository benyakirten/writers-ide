import type { Node } from 'prosemirror-model';
import { serializeDocument } from './document';
import { checkCatalog, checkPayload, native } from './protocol';
import type { Catalog, SaveOptions, SaveRequest } from './protocol';

type DocumentVersion = readonly [id: string, doc: Node];
type Attempt = Readonly<{ request: SaveRequest; documents: readonly DocumentVersion[] }>;
type Timing = { preparationMs: number; roundTripMs: number; writeMs?: number };
type LaneInputs = {
	catalog: () => Catalog;
	documents: () => Iterable<DocumentVersion>;
	takeOptions: () => SaveOptions;
	onChange: () => void;
};

const MAX_SNAPSHOT_PAYLOAD_BYTES = 192 * 1024;

function sameCatalog(left: Catalog, right: Catalog): boolean {
	const leftItems = new Map(left.items.map((item) => [item.id, item]));
	const leftLinks = new Set(left.references.map(referenceKey));
	return (
		left.revision === right.revision &&
		left.items.length === right.items.length &&
		left.references.length === right.references.length &&
		right.items.every(matchesItem) &&
		right.references.every((link) => leftLinks.has(referenceKey(link)))
	);

	function matchesItem(item: Catalog['items'][number]): boolean {
		const captured = leftItems.get(item.id);
		return (
			captured !== undefined &&
			captured.parentId === item.parentId &&
			captured.position === item.position &&
			captured.title === item.title &&
			captured.format === item.format &&
			captured.formatVersion === item.formatVersion
		);
	}
}

function referenceKey(link: Catalog['references'][number]): string {
	return JSON.stringify([link.sourceId, link.targetId]);
}

export class SaveLane {
	storedRevision: number;
	busy = false;
	pending = false;
	needsRetry = false;
	message = 'Catalog opened. Select a text to load it.';
	timing: Timing | undefined;
	private uncertain: Attempt | undefined;
	private readonly storedDocs = new Map<string, Node>();

	constructor(
		revision: number,
		private readonly inputs: LaneInputs,
	) {
		this.storedRevision = revision;
	}

	rememberLoaded(id: string, doc: Node): void {
		this.storedDocs.set(id, doc);
	}

	async request(): Promise<void> {
		if (this.busy) {
			this.pending = true;
			this.inputs.onChange();
			return;
		}
		this.busy = true;
		this.inputs.onChange();
		try {
			if (this.uncertain) {
				this.message = 'Checking disk before retry…';
				this.inputs.onChange();
				await this.reconcile(this.uncertain);
			}
			this.needsRetry = false;
			while (this.inputs.catalog().revision > this.storedRevision) {
				this.pending = false;
				await this.saveOnce();
				if (this.needsRetry) {
					return;
				}
				if (!this.pending) {
					break;
				}
			}
			this.pending = false;
		} catch (error) {
			this.needsRetry = true;
			this.message = `Retry required: ${String(error)}`;
		} finally {
			this.busy = false;
			this.inputs.onChange();
		}
	}

	private capture(): Attempt {
		const expectedRevision = this.storedRevision;
		const catalog = this.inputs.catalog();
		const documents: DocumentVersion[] = [];
		for (const version of this.inputs.documents()) {
			const [id, doc] = version;
			if (this.storedDocs.get(id) !== doc) {
				documents.push(version);
			}
		}
		const payloads = documents.map(([id, doc]) => serializeDocument(id, doc));
		const totalBytes = payloads.reduce((total, payload) => total + payload.bytes.length, 0);
		if (totalBytes > MAX_SNAPSHOT_PAYLOAD_BYTES) {
			throw new Error('Changed payloads exceed the fixture limit.');
		}
		return { request: { expectedRevision, catalog, payloads }, documents };
	}

	private async saveOnce(): Promise<void> {
		const preparationStart = performance.now();
		const attempt = this.capture();
		const preparationMs = performance.now() - preparationStart;
		const options = this.inputs.takeOptions();
		const revision = attempt.request.catalog.revision;
		this.message = `Saving revision ${revision}…`;
		this.timing = undefined;
		this.inputs.onChange();

		const invokeStart = performance.now();
		try {
			const receipt = await native.save(attempt.request, options);
			const roundTripMs = performance.now() - invokeStart;
			this.timing = { preparationMs, roundTripMs, writeMs: receipt.writeMs };
			if (receipt.revision !== revision) {
				throw new Error(`Unexpected receipt for revision ${receipt.revision}.`);
			}
			this.accept(attempt);
			this.message = `Saved revision ${revision}.`;
		} catch (error) {
			this.timing = { preparationMs, roundTripMs: performance.now() - invokeStart };
			this.uncertain = attempt;
			this.message = 'Save did not return a valid receipt. Checking disk…';
			this.inputs.onChange();
			let result: 'unchanged' | 'committed';
			try {
				result = await this.reconcile(attempt);
			} catch (checkError) {
				throw new Error(`${String(error)} Disk verification failed: ${String(checkError)}`);
			}
			if (result === 'unchanged') {
				throw new Error(`${String(error)} Disk is still at revision ${this.storedRevision}.`);
			}
			this.message = `Disk confirms revision ${revision}; the save receipt was missing or invalid.`;
			// A rejected invoke never starts the pending save on its own.
			this.needsRetry = this.inputs.catalog().revision > this.storedRevision;
		}
	}

	private accept(attempt: Attempt): void {
		this.storedRevision = attempt.request.catalog.revision;
		for (const [id, doc] of attempt.documents) {
			this.storedDocs.set(id, doc);
		}
		this.uncertain = undefined;
	}

	private async reconcile(attempt: Attempt): Promise<'unchanged' | 'committed'> {
		const disk = await native.readCatalog();
		checkCatalog(disk);
		if (disk.revision === attempt.request.expectedRevision) {
			this.uncertain = undefined;
			return 'unchanged';
		}
		if (!sameCatalog(attempt.request.catalog, disk)) {
			throw new Error(`Stored revision ${disk.revision} does not match the attempted snapshot.`);
		}
		for (const payload of attempt.request.payloads) {
			const stored = await native.readPayload(payload.id);
			checkPayload(stored, payload.id);
			const matches = stored.bytes.every((byte, index) => byte === payload.bytes[index]);
			if (stored.bytes.length !== payload.bytes.length || !matches) {
				throw new Error(`Stored payload ${payload.id} does not match the attempted snapshot.`);
			}
		}
		this.accept(attempt);
		return 'committed';
	}
}
