import type { Meta, StoryObj } from '@storybook/svelte';
import SelectFixture from './SelectFixture.svelte';

const meta = {
	title: 'Components/Select',
	id: 'components-select',
	component: SelectFixture,
	args: { count: 1000, initialSelection: 1, readonly: false },
	argTypes: {
		count: { type: 'number' },
		initialSelection: { type: 'number' },
		readonly: { type: 'boolean' },
	},
} satisfies Meta<{ count?: number; initialSelection?: number; readonly?: boolean }>;

export default meta;
export const Projects: StoryObj<typeof meta> = {};
