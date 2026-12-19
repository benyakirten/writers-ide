import type { StorybookConfig } from '@storybook/sveltekit';

const config: StorybookConfig = {
	stories: [
		'../src/**/*.mdx',
		'../src/**/*.stories.@(js|ts|svelte)',
		'../packages-js/components/**/*.stories.@(js|ts|svelte)',
	],
	addons: ['@storybook/addon-svelte-csf', '@storybook/addon-docs', '@chromatic-com/storybook'],
	framework: {
		name: '@storybook/sveltekit',
		options: {},
	},
};
export default config;
