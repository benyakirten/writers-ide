import { invoke, type SaveOptions } from './protocol';

export type IncrementalLoadProfile = 'baseline' | 'chapter' | 'outline';
export type IncrementalRestartPhase = 'create' | 'reopen';

declare global {
	interface Window {
		__WIDE_INCREMENTAL_SESSION__?: boolean;
		__WIDE_INCREMENTAL_WRITING_PREVIEW__?: boolean;
		__WIDE_MANUAL_SAMPLE_PROJECT__?: boolean;
		__WIDE_INCREMENTAL_RESTART_PHASE__?: IncrementalRestartPhase;
		__WIDE_INCREMENTAL_BENCHMARK__?: number;
		__WIDE_INCREMENTAL_LOAD_BENCHMARK__?: IncrementalLoadProfile;
		__WIDE_INCREMENTAL_LOAD_RAW__?: boolean;
	}
}

export type IncrementalItem = Readonly<{
	id: string;
	title: string;
	parentId: string | null;
	position: number;
	kind: 'book' | 'chapter' | 'note';
	bodyVersion: number | null;
}>;

export type IncrementalCatalog = Readonly<{
	revision: number;
	savedPoint: number;
	point: number;
	parent: number | null;
	items: readonly IncrementalItem[];
	readMs: number;
}>;

export type IncrementalBody = Readonly<{ version: number; text: string; readMs: number }>;

export type IncrementalAction =
	| Readonly<{ kind: 'append'; chapter?: string; note?: string; moveTo?: string }>
	| Readonly<{ kind: 'select'; point: number }>;

export type IncrementalRequest = Readonly<{
	expectedRevision: number;
	expectedPoint: number;
	action: IncrementalAction;
}>;

export type IncrementalReceipt = Readonly<{
	revision: number;
	point: number;
	parent: number | null;
	writeMs: number;
	commitMs: number;
	pauseMs: number;
	nativeMs: number;
	bodyWrites: number;
	placementWrites: number;
}>;

export type IncrementalBenchmarkStats = Readonly<{
	points: number;
	items: number;
	bodies: number;
	references: number;
	bodyBytes: number;
	databaseBytes: number;
	walBytes: number;
	pageBytes: number;
}>;

export type IncrementalPort = {
	catalog: (point?: number) => Promise<IncrementalCatalog>;
	body: (point: number, itemId: string) => Promise<IncrementalBody>;
	save: (request: IncrementalRequest, options: SaveOptions) => Promise<IncrementalReceipt>;
};

export const incrementalNative = {
	catalog: (point?: number) => invoke<IncrementalCatalog>('incremental_catalog', { point }),
	body: (point: number, itemId: string) =>
		invoke<IncrementalBody>('incremental_body', { point, itemId }),
	save: (request: IncrementalRequest, options: SaveOptions) =>
		invoke<IncrementalReceipt>('incremental_save', { request, ...options }),
	status: () => invoke<{ paused: boolean }>('incremental_status'),
	release: () => invoke<void>('incremental_release'),
	benchmarkStats: () => invoke<IncrementalBenchmarkStats>('incremental_benchmark_stats'),
} satisfies IncrementalPort & {
	status: () => Promise<{ paused: boolean }>;
	release: () => Promise<void>;
	benchmarkStats: () => Promise<IncrementalBenchmarkStats>;
};
