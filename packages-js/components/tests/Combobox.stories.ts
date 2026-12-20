import type { Meta, StoryObj } from '@storybook/svelte';
import AsyncSearchPrototype from './AsyncSearchPrototype.svelte';
import SelectFixture from './SelectFixture.svelte';

type AsyncSearchArgs = {
	debounceMs?: number;
	responseMs?: number;
	pageSize?: number;
	multiple?: boolean;
};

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
	args: { debounceMs: 350, responseMs: 1100, pageSize: 5, multiple: false },
	argTypes: {
		debounceMs: { type: 'number', control: { type: 'number', min: 0 } },
		responseMs: { type: 'number', control: { type: 'number', min: 0 } },
		pageSize: { type: 'number', control: { type: 'number', min: 1, max: 12, step: 1 } },
		multiple: { type: 'boolean' },
	},
	parameters: { controls: { include: ['debounceMs', 'responseMs', 'pageSize', 'multiple'] } },
	render({ debounceMs, responseMs, pageSize, multiple }) {
		return {
			Component: AsyncSearchPrototype,
			props: { debounceMs, responseMs, pageSize, multiple },
		};
	},
};
