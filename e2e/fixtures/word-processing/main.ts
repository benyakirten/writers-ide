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
const fixtureCase = new URLSearchParams(window.location.search).get('case');
switch (fixtureCase) {
	case 'discard-fence':
		mount(DiscardFence, { target });
		break;
	case 'authored-content':
		mount(AuthoredContentFixture, { target });
		break;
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
