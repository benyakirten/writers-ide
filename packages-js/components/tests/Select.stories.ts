import type { Meta, StoryObj } from '@storybook/svelte';
import AsyncSearchPrototype from './AsyncSearchPrototype.svelte';
import SelectFixture from './SelectFixture.svelte';

type ScrollPaginationArgs = { pageSize?: number; responseMs?: number; multiple?: boolean };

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
export const ScrollPagination: StoryObj<ScrollPaginationArgs> = {
	args: { pageSize: 5, responseMs: 1100, multiple: false },
	argTypes: {
		pageSize: { type: 'number', control: { type: 'number', min: 1, max: 12, step: 1 } },
		responseMs: { type: 'number', control: { type: 'number', min: 0 } },
		multiple: { type: 'boolean' },
	},
	parameters: { controls: { include: ['pageSize', 'responseMs', 'multiple'] } },
	render({ pageSize, responseMs, multiple }) {
		return {
			Component: AsyncSearchPrototype,
			props: { pageSize, responseMs, multiple, searchable: false },
		};
	},
};
