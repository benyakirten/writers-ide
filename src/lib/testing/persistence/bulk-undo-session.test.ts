import { describe, expect, it, vi } from 'vitest';
import { BulkUndoSession } from '../../../../prototypes/save-reopen/frontend/bulk-undo-session';
import type {
	IncrementalBody,
	IncrementalCatalog,
	IncrementalItem,
	IncrementalPort,
} from '../../../../prototypes/save-reopen/frontend/incremental-protocol';

const five = 'chapter';
const six = 'chapter-6';
const activePoint = 62;
const parentPoint = 61;

function catalog(point: number): IncrementalCatalog {
	const items: IncrementalItem[] = [five, six].map((id, position) => ({
		id,
		title: id,
		parentId: 'book-a',
		position,
		kind: 'chapter',
		bodyVersion: point,
	}));
	return {
		point,
		parent: point - 1,
		revision: activePoint,
		savedPoint: activePoint,
		items,
		readMs: 0,
	};
}

function body(version: number, text: string): IncrementalBody {
	const content = [{ type: 'text', text }];
	return { version, text: JSON.stringify([{ type: 'paragraph', content }]), readMs: 0 };
}

function createPort() {
	return {
		catalog: vi.fn<IncrementalPort['catalog']>(async (point = activePoint) => catalog(point)),
		body: vi.fn<IncrementalPort['body']>(async (point, id) => body(point, `${id} at ${point}`)),
	};
}

function deferred<T>() {
	let resolve!: (value: T) => void;
	let reject!: (cause: unknown) => void;
	const pending = new Promise<T>((accept, decline) => {
		resolve = accept;
		reject = decline;
	});
	return { pending, resolve, reject };
}

function shownText(session: BulkUndoSession): string | undefined {
	const { view } = session.current;
	return view.kind === 'ready' ? view.doc.textContent : undefined;
}

describe('bulk Undo session', () => {
	it('installs the parent catalog and loading target together, then skips decoding superseded responses', async () => {
		const port = createPort();
		const delayed = deferred<IncrementalBody>();
		const notify = vi.fn();
		const session = await BulkUndoSession.open(port, notify);
		port.body.mockReturnValueOnce(delayed.pending);
		expect(shownText(session)).toBe('chapter at 62');
		await expect(session.undo()).resolves.toBe(true);
		expect(session.current).toMatchObject({
			catalog: { point: parentPoint, savedPoint: activePoint },
			view: { kind: 'loading', target: { point: parentPoint, itemId: five } },
			canUndo: false,
		});
		expect(shownText(session)).toBeUndefined();
		await expect(session.selectChapter(six)).resolves.toBe(true);
		const visible = session.current.view;
		delayed.resolve({ version: parentPoint, text: 'Invalid authored JSON', readMs: 0 });
		await delayed.pending;
		expect(session.current.ignoredLoads).toBe(1);
		expect(session.current.view).toBe(visible);
		expect(shownText(session)).toBe('chapter-6 at 61');
		expect(port.body.mock.calls).toEqual([
			[62, five],
			[61, five],
			[61, six],
		]);
	});

	it('keeps the current point in place while the parent metadata is pending', async () => {
		const port = createPort();
		const session = await BulkUndoSession.open(port, () => {});
		const parent = deferred<IncrementalCatalog>();
		port.catalog.mockReturnValueOnce(parent.pending);
		const undo = session.undo();
		expect(session.current.undoPending).toBe(true);
		expect(session.current.catalog.point).toBe(activePoint);
		expect(shownText(session)).toBe('chapter at 62');
		await expect(session.selectChapter(six)).resolves.toBe(false);
		await expect(session.undo()).resolves.toBe(false);
		expect(port.body).toHaveBeenCalledTimes(1);
		parent.resolve(catalog(parentPoint));
		await expect(undo).resolves.toBe(true);
		expect(session.current.catalog.point).toBe(parentPoint);
		expect(port.body.mock.calls).toEqual([
			[62, five],
			[61, five],
		]);
	});

	it('ignores errors from a superseded request even when the new target has the same IDs', async () => {
		const port = createPort();
		const session = await BulkUndoSession.open(port, () => {});
		const delayed = deferred<IncrementalBody>();
		port.body.mockReturnValueOnce(delayed.pending);
		const older = session.selectChapter(six);
		await expect(session.selectChapter(six)).resolves.toBe(true);
		const visible = session.current.view;
		delayed.reject(new Error('Superseded read failed'));
		await expect(older).resolves.toBe(false);
		expect(session.current.view).toBe(visible);
		expect(session.current.ignoredLoads).toBe(1);
	});

	it('keeps the old view if the parent catalog is stale or missing the selected chapter', async () => {
		const port = createPort();
		const session = await BulkUndoSession.open(port, () => {});
		const before = session.current;
		port.catalog.mockResolvedValueOnce({ ...catalog(parentPoint), revision: 63 });
		await expect(session.undo()).rejects.toThrow('saved history changed');
		port.catalog.mockResolvedValueOnce({ ...catalog(parentPoint), items: [] });
		await expect(session.undo()).rejects.toThrow('No chapter body reference');
		expect(session.current).toEqual(before);
		expect(port.body).toHaveBeenCalledTimes(1);
	});

	it('shows an error, not old content, if the requested body version is wrong', async () => {
		const port = createPort();
		const session = await BulkUndoSession.open(port, () => {});
		port.body.mockResolvedValueOnce(body(99, 'Unexpected version'));
		await expect(session.selectChapter(six)).resolves.toBe(false);
		expect(session.current.view).toMatchObject({
			kind: 'error',
			target: { itemId: six, bodyVersion: activePoint },
			message: expect.stringContaining('catalog version'),
		});
		expect(shownText(session)).toBeUndefined();
		await expect(session.selectChapter(six)).resolves.toBe(true);
		expect(shownText(session)).toBe('chapter-6 at 62');
	});

	it('does not publish a pending body after disposal', async () => {
		const port = createPort();
		const notify = vi.fn();
		const session = await BulkUndoSession.open(port, notify);
		const delayed = deferred<IncrementalBody>();
		port.body.mockReturnValueOnce(delayed.pending);
		const loading = session.selectChapter(six);
		session.dispose();
		notify.mockClear();
		delayed.resolve(body(activePoint, 'Late body'));
		await expect(loading).resolves.toBe(false);
		await expect(session.undo()).resolves.toBe(false);
		expect(notify).not.toHaveBeenCalled();
	});
});
