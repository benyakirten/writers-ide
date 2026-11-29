import { mount } from 'svelte';
import ManifestFixture from './ManifestFixture.svelte';
import { createFixture } from './runtime';

const target = document.getElementById('fixture');
if (!target) {
	throw new Error('Missing manifest-runtime fixture mount point');
}
const fixture = createFixture(new URLSearchParams(location.search).has('disabled-second'));
window.manifestFixture = fixture;
mount(ManifestFixture, { target, props: { fixture } });
window.addEventListener('pagehide', () => fixture.dispose(), { once: true });
