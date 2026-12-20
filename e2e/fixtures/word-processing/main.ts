import { mount } from 'svelte';
import WordProcessingFixture from './WordProcessingFixture.svelte';
import DiscardFence from './DiscardFence.svelte';
import AuthoredContentFixture from './AuthoredContentFixture.svelte';
import LayoutMarkersFixture from './LayoutMarkersFixture.svelte';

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
	default:
		mount(WordProcessingFixture, { target });
}
