import { mount } from 'svelte';
import type { IncrementalLoadProfile } from './incremental-protocol';
import './protocol';

declare global {
	interface Window {
		__WIDE_INCREMENTAL_BULK_UNDO__?: boolean;
		__WIDE_BULK_UNDO_BENCHMARK__?: IncrementalLoadProfile;
	}
}

if (window.__WIDE_INCREMENTAL_TRANSFER_BENCHMARK__ === true) {
	const { runIncrementalTransferBenchmark } = await import('./incremental-transfer-benchmark');
	await runIncrementalTransferBenchmark();
} else if (window.__WIDE_INCREMENTAL_BULK_UNDO__ === true) {
	const { default: Fixture } = await import('./BulkUndoFixture.svelte');
	const target = document.querySelector('main');
	if (!target) {
		throw new Error('Missing fixture mount');
	}
	target.replaceChildren();
	mount(Fixture, { target });
} else if (window.__WIDE_INCREMENTAL_SESSION__ || window.__WIDE_PROJECT_SESSION__) {
	const { default: Fixture } = window.__WIDE_INCREMENTAL_SESSION__
		? await import('./IncrementalSessionFixture.svelte')
		: await import('./ProjectSessionFixture.svelte');
	const target = document.querySelector('main');
	if (!target) {
		throw new Error('Missing fixture mount');
	}
	target.replaceChildren();
	mount(Fixture, { target });
} else {
	await import('./main');
}
