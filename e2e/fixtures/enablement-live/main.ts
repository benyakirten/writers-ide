import { mount } from 'svelte';
import Fixture from './Fixture.svelte';
const target = document.getElementById('fixture');
if (!target) {
	throw new Error('Missing enablement fixture mount point');
}
mount(Fixture, { target });
