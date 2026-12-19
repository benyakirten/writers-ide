import type { Meta, StoryObj } from '@storybook/svelte';
import SelectFixture from './SelectFixture.svelte';

const meta = {
	title: 'Components/Select',
	id: 'components-select',
	component: SelectFixture,
	args: { count: 1000, initialSelection: 1, readonly: false, disableSecond: false },
	argTypes: {
		count: { type: 'number' },
		initialSelection: { type: 'number' },
		readonly: { type: 'boolean' },
		custom: { type: 'boolean' },
		disableSecond: { type: 'boolean' },
	},
} satisfies Meta<{
	count?: number;
	initialSelection?: number;
	readonly?: boolean;
	multiple?: boolean;
	custom?: boolean;
	disableSecond?: boolean;
}>;

export default meta;
export const Projects: StoryObj<typeof meta> = {};
export const Multiple: StoryObj<typeof meta> = { args: { multiple: true, custom: true } };
