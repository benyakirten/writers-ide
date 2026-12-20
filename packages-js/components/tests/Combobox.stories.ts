import type { Meta, StoryObj } from '@storybook/svelte';
import AsyncSearchPrototype from './AsyncSearchPrototype.svelte';
import SelectFixture from './SelectFixture.svelte';

type AsyncSearchArgs = { debounceMs?: number; responseMs?: number; loadingDelay?: number };

const meta = {
	title: 'Components/Combobox',
	id: 'components-combobox',
	component: SelectFixture,
	args: { count: 1000, initialSelection: 1, readonly: false, searchable: true },
	argTypes: {
		count: { type: 'number' },
		initialSelection: { type: 'number' },
		readonly: { type: 'boolean' },
		searchable: { control: false },
	},
} satisfies Meta<{
	count?: number;
	initialSelection?: number;
	readonly?: boolean;
	searchable?: boolean;
	multiple?: boolean;
	custom?: boolean;
}>;

export default meta;
export const Projects: StoryObj<typeof meta> = {};
export const Multiple: StoryObj<typeof meta> = { args: { multiple: true, custom: true } };
export const AsyncSearch: StoryObj<AsyncSearchArgs> = {
	args: { debounceMs: 350, responseMs: 1100, loadingDelay: 500 },
	argTypes: {
		debounceMs: { type: 'number', control: { type: 'number', min: 0 } },
		responseMs: { type: 'number', control: { type: 'number', min: 0 } },
		loadingDelay: { type: 'number', control: { type: 'number', min: 0 } },
	},
	parameters: { controls: { include: ['debounceMs', 'responseMs', 'loadingDelay'] } },
	render({ debounceMs, responseMs, loadingDelay }) {
		return { Component: AsyncSearchPrototype, props: { debounceMs, responseMs, loadingDelay } };
	},
};
