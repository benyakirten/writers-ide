import { mount } from 'svelte';
import WordProcessingFixture from './WordProcessingFixture.svelte';
import DiscardFence from './DiscardFence.svelte';

const target = document.getElementById('fixture');
if (!target) {
	throw new Error('Missing word-processing fixture mount point');
}
const fixtureCase = new URLSearchParams(window.location.search).get('case');
mount(fixtureCase === 'discard-fence' ? DiscardFence : WordProcessingFixture, { target });
