import { mount } from 'svelte';
import './protocol';

if (window.__WIDE_PROJECT_SESSION__) {
	const { default: ProjectSessionFixture } = await import('./ProjectSessionFixture.svelte');
	const target = document.querySelector('main');
	if (!target) {
		throw new Error('Missing fixture mount');
	}
	target.replaceChildren();
	mount(ProjectSessionFixture, { target });
} else {
	await import('./main');
}
