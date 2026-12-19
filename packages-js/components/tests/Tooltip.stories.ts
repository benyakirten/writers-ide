import type { Meta, StoryObj } from '@storybook/svelte';
import TooltipFixture from './TooltipFixture.svelte';

const meta = {
	title: 'Components/Tooltip composition',
	id: 'components-tooltip-composition',
	component: TooltipFixture,
	args: { disabled: false, showFirst: true, showSecond: true },
	argTypes: {
		disabled: { type: 'boolean' },
		showFirst: { type: 'boolean' },
		showSecond: { type: 'boolean' },
	},
} satisfies Meta<{
	disabled?: boolean;
	showFirst?: boolean;
	showSecond?: boolean;
}>;

export default meta;
export const SharedProvider: StoryObj<typeof meta> = {};
