import type { Meta, StoryObj } from '@storybook/svelte';
import SelectFixture from './SelectFixture.svelte';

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
