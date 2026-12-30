import { untrack } from 'svelte';
import PageLayout from '$lib/editor/state/pagination/page-layout.svelte';
import { PageObserver } from '$lib/editor/state/pagination/page-observer.svelte';
import Editors from '$lib/editor/prosemirror/prose-mirror-editor.svelte';
import { workQueue, type WorkHandle } from '$lib/editor/state/work-queue.svelte';
import { EditorMutationGate, editorMutationGate } from '$lib/editor/state/editor-mutation-gate';

type PaginationJob = {
	viewId: string;
	revision: number;
	startedAt: number;
	dismissed: boolean;
	handle: WorkHandle;
};

export class PaginationQueue {
	jobs = $state.raw<PaginationJob[]>([]);
	now = $state(0);

	private owners = 0;
	private handles = new Set<WorkHandle>();
	private stop?: () => void;

	constructor(private readonly gate: EditorMutationGate = editorMutationGate) {}

	private cancelOwnedWork() {
		const handles = [...this.handles];
		this.handles.clear();
		this.jobs = [];
		for (const handle of handles) {
			handle.cancel();
		}
	}

	get catchUp() {
		return this.jobs.find((job) => this.showCatchUp(job, false));
	}

	isCatchingUpInline(viewId: string): boolean {
		const job = this.jobs.find((job) => job.viewId === viewId);
		return !!job && this.showCatchUp(job, true);
	}

	private showCatchUp(job: PaginationJob, inline: boolean): boolean {
		const data = PageObserver.map[job.viewId];
		return (
			!!data &&
			!!data.inlineCatchUp === inline &&
			data.paginatedTo < PageObserver.target(data) &&
			!job.dismissed &&
			(job.handle.status === 'running' || job.handle.status === 'queued') &&
			this.now - job.startedAt >= 1000
		);
	}

	dismiss(viewId: string) {
		this.jobs = this.jobs.map((job) => (job.viewId === viewId ? { ...job, dismissed: true } : job));
	}

	start(): () => void {
		const firstOwner = this.owners === 0;
		this.owners++;
		if (firstOwner) {
			const stopWork = workQueue.start();
			const unsubscribe = this.gate.subscribe(() => this.cancelOwnedWork());
			const dispose = $effect.root(() => {
				$effect(() => {
					const requests = Object.values(PageObserver.map).map((data) => ({
						viewId: data.viewId,
						revision: data.revision,
						from: data.paginatedTo,
						to: PageObserver.target(data),
					}));
					untrack(() => this.sync(requests));
				});
			});
			this.now = performance.now();
			const timer = setInterval(() => {
				this.now = performance.now();
			}, 200);
			this.stop = () => {
				dispose();
				clearInterval(timer);
				unsubscribe();
				this.cancelOwnedWork();
				stopWork();
			};
		}
		let stopped = false;
		return () => {
			if (stopped) {
				return;
			}
			stopped = true;
			this.owners--;
			if (this.owners === 0) {
				this.stop?.();
				this.stop = undefined;
			}
		};
	}

	private sync(requests: { viewId: string; revision: number; from: number; to: number }[]) {
		if (this.gate.confirmed) {
			return;
		}
		for (const handle of this.handles) {
			if (['completed', 'cancelled', 'failed'].includes(handle.status)) {
				this.handles.delete(handle);
			}
		}
		for (const job of this.jobs) {
			const request = requests.find((item) => item.viewId === job.viewId);
			if (
				!request ||
				request.revision !== job.revision ||
				(request.from >= request.to && job.handle.status === 'paused')
			) {
				job.handle.cancel();
			}
		}
		this.jobs = this.jobs.filter((job) => {
			const request = requests.find((item) => item.viewId === job.viewId);
			return request && request.revision === job.revision && request.from < request.to;
		});
		for (const request of requests) {
			if (request.from >= request.to || this.jobs.some((job) => job.viewId === request.viewId)) {
				continue;
			}
			const editor = Editors.getView(request.viewId);
			if (!editor) {
				continue;
			}
			const gate = this.gate;
			if (gate.confirmed) {
				return;
			}

			const handle = workQueue.enqueue({
				key: `pagination:${request.viewId}`,
				documentId: editor.documentId,
				viewId: request.viewId,
				label: `Paginating ${editor.name}`,
				priority: 'interactive',
				create: function* ({ signal }) {
					while (!signal.aborted && !gate.confirmed) {
						const data = PageObserver.map[request.viewId];
						if (!data || data.revision !== request.revision) {
							return;
						}
						const target = PageObserver.target(data);
						if (data.paginatedTo >= target) {
							return;
						}
						if (editor.view.composing) {
							yield;
							continue;
						}
						const from = data.paginatedTo;
						// Keep only one page's preparation in a step; targets are re-read after each yield.
						const layout = editor.projectChapterLayout ?? PageLayout;
						const iter = layout.paginateRange(
							editor.documentId,
							editor.view,
							from,
							from + 1,
							signal,
						);
						try {
							// Check before next(): resuming the page iterator can dispatch transactions.
							while (!signal.aborted && !gate.confirmed && data.revision === request.revision) {
								const step = iter.next();
								if (
									step.done ||
									signal.aborted ||
									gate.confirmed ||
									data.revision !== request.revision
								) {
									break;
								}
								data.paginatedTo = step.value;
								yield { completed: step.value, total: PageObserver.target(data) };
							}
						} finally {
							iter.return(from);
						}
					}
				},
			});

			if (gate.confirmed) {
				handle.cancel();
				return;
			}
			this.handles.add(handle);
			this.jobs = [
				...this.jobs,
				{
					viewId: request.viewId,
					revision: request.revision,
					startedAt: performance.now(),
					dismissed: false,
					handle,
				},
			];
		}
	}
}

export const PageQueue = new PaginationQueue();
