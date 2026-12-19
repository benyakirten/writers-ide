import type { Meta, StoryObj } from '@storybook/svelte';
import MenuFixture from './MenuFixture.svelte';

const meta = {
	title: 'Components/Dropdown menu',
	id: 'components-dropdown-menu',
	component: MenuFixture,
	args: { atBottom: false },
	argTypes: { atBottom: { type: 'boolean' } },
} satisfies Meta<{ atBottom?: boolean }>;

export default meta;
export const BarSettings: StoryObj<typeof meta> = {};
