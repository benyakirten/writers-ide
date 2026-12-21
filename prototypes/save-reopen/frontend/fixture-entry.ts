import { mount } from 'svelte';
import type { BulkUndoBenchmarkOptions } from './bulk-undo-benchmark';
import './protocol';

declare global {
	interface Window {
		__WIDE_INPUT_OBSERVATION__?: boolean;
		__WIDE_INCREMENTAL_BULK_UNDO__?: boolean;
		__WIDE_BULK_UNDO_BENCHMARK__?: BulkUndoBenchmarkOptions;
	}
}

if (window.__WIDE_INPUT_OBSERVATION__ === true) {
	const { default: Fixture } = await import('./InputObservationFixture.svelte');
	const target = document.querySelector('main');
	if (!target) {
		throw new Error('Missing fixture mount');
	}
	target.replaceChildren();
	mount(Fixture, { target });
} else if (window.__WIDE_INCREMENTAL_TRANSFER_BENCHMARK__ === true) {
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
