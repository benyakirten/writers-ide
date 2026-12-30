import { mount } from 'svelte';
import WordProcessingFixture from './WordProcessingFixture.svelte';
import DiscardFence from './DiscardFence.svelte';
import AuthoredContentFixture from './AuthoredContentFixture.svelte';
import LayoutMarkersFixture from './LayoutMarkersFixture.svelte';
import AuthoredProjectHistoryFixture from './AuthoredProjectHistoryFixture.svelte';
import AuthoredSaveSourceFixture from './AuthoredSaveSourceFixture.svelte';
import AuthoredPreviewFixture from './AuthoredPreviewFixture.svelte';
import ManuscriptBoundaryFixture from './ManuscriptBoundaryFixture.svelte';
import IncrementalManuscriptFixture from './IncrementalManuscriptFixture.svelte';

const target = document.getElementById('fixture');
if (!target) {
	throw new Error('Missing word-processing fixture mount point');
}
const params = new URLSearchParams(window.location.search);
const fixtureCase = params.get('case');
switch (fixtureCase) {
	case 'discard-fence':
		mount(DiscardFence, { target });
		break;
	case 'authored-content':
		mount(AuthoredContentFixture, { target });
		break;
	case 'git-history-workspace': {
		const check = params.get('check') === '1';
		const contiguous = !check && params.get('contiguous') === '1';
		const restart = params.get('restart');
		const restartPhase =
			contiguous && (restart === 'write' || restart === 'read') ? restart : undefined;
		const scale = contiguous ? params.get('scale') : null;
		const scalingChapters =
			scale === '2' || scale === '8' || scale === '16' ? Number(scale) : undefined;
		const record = scalingChapters === undefined ? null : params.get('record');
		const recordMode = record === 'sync' || record === 'cooperative' ? record : undefined;
		const switching = scalingChapters === undefined ? null : params.get('switch');
		const stagedSwitch =
			switching === 'viewport' || switching === 'viewport-restart' || switching === 'cooperative'
				? switching
				: switching === 'staged'
					? 'sync'
					: undefined;
		const cooperativeOpen =
			!!recordMode ||
			!!stagedSwitch ||
			(scalingChapters !== undefined && params.get('open') === 'cooperative');
		const manualRepeat =
			scalingChapters === 16 &&
			stagedSwitch === 'viewport-restart' &&
			params.get('manualRepeat') === '1';
		const manualClipboard =
			scalingChapters === 2 &&
			stagedSwitch === 'viewport-restart' &&
			params.get('manualClipboard') === '1';
		void import('./GitTrialWorkspace.svelte').then(({ default: fixture }) => {
			mount(fixture, {
				target,
				props: {
					check,
					contiguous,
					restartPhase,
					scalingChapters,
					cooperativeOpen,
					recordMode,
					stagedSwitch,
					manualRepeat,
					manualClipboard,
				},
			});
		});
		break;
	}
	case 'git-history-trial':
	case 'paginated-project-chapter': {
		const gitTrial = fixtureCase === 'git-history-trial';
		const restart = gitTrial ? params.get('restart') : null;
		const chooseCopy = gitTrial && params.get('copy') === '1';
		const checkCopy = gitTrial && params.get('copyCheck') === '1';
		const restartPhase = restart === 'write' || restart === 'read' ? restart : undefined;
		void import('./PaginatedProjectChapterFixture.svelte').then(({ default: fixture }) => {
			mount(fixture, {
				target,
				props: {
					marked: gitTrial || params.get('markers') === '1',
					repair: gitTrial || params.get('repair') === '1',
					gitTrial,
					checkTrial:
						gitTrial && (params.get('check') === '1' || restartPhase !== undefined || checkCopy),
					chooseCopy,
					checkCopy,
					restartPhase,
				},
			});
		});
		break;
	}
	case 'layout-markers':
		mount(LayoutMarkersFixture, { target });
		break;
	case 'authored-preview':
		mount(AuthoredPreviewFixture, { target });
		break;
	case 'authored-save-source':
		mount(AuthoredSaveSourceFixture, { target });
		break;
	case 'authored-project-history':
		mount(AuthoredProjectHistoryFixture, { target });
		break;
	case 'paginated-incremental-manuscript':
		mount(IncrementalManuscriptFixture, { target, props: { paginated: true } });
		break;
	case 'incremental-manuscript':
		mount(IncrementalManuscriptFixture, { target });
		break;
	case 'mounted-page-window':
		void import('./MountedPageWindowFixture.svelte').then(({ default: fixture }) => {
			mount(fixture, {
				target,
				props: {
					windowed: params.get('windowed') === '1',
					logicalSelection: params.get('logical') === '1',
					remapProbe: params.get('remap') === '1',
				},
			});
		});
		break;
	case 'sparse-manuscript': {
		const strategy = params.get('strategy') === 'windowed' ? 'windowed' : 'contiguous';
		void import('./SparseManuscriptFixture.svelte').then(async ({ default: fixture }) => {
			if (params.get('native') === '1') {
				const { createNativeManuscriptBenchmark } = await import('./native-manuscript-benchmark');
				const run = createNativeManuscriptBenchmark(strategy);
				await run(mount(fixture, { target, props: { strategy } }));
			} else {
				mount(fixture, { target, props: { strategy } });
			}
		});
		break;
	}
	case 'native-branching-undo': {
		const input = params.get('store');
		const store = input === 'git' || input === 'sqlite' ? input : undefined;
		void import('./NativeBranchingUndoFixture.svelte').then(({ default: fixture }) => {
			mount(fixture, { target, props: { store } });
		});
		break;
	}
	case 'native-bulk-manuscript': {
		const count = params.get('chapters') === '32' ? 32 : 64;
		const chapterAdd = params.get('workload') === 'chapter-add';
		const paginated = params.get('layout') !== 'off';
		void import('./NativeBulkManuscriptFixture.svelte').then(({ default: fixture }) => {
			mount(fixture, { target, props: { count, chapterAdd, paginated } });
		});
		break;
	}
	case 'editable-stacked-manuscript':
		mount(ManuscriptBoundaryFixture, { target, props: { stacked: 'manuscript' } });
		break;
	case 'editable-stacked-paragraph':
		mount(ManuscriptBoundaryFixture, { target, props: { stacked: 'paragraph' } });
		break;
	case 'editable-spanning-paragraph':
		mount(ManuscriptBoundaryFixture, { target, props: { fragmented: true } });
		break;
	case 'editable-manuscript-pages':
		mount(ManuscriptBoundaryFixture, { target, props: { paginated: true } });
		break;
	case 'manuscript-boundary':
		mount(ManuscriptBoundaryFixture, { target });
		break;
	default:
		mount(WordProcessingFixture, { target });
}
