import type { Meta, StoryObj } from '@storybook/svelte';
import AsyncSearchPrototype from './AsyncSearchPrototype.svelte';

const meta = {
	title: 'Prototypes/Async search',
	id: 'prototypes-async-search',
	component: AsyncSearchPrototype,
	args: { debounceMs: 350, responseMs: 1100, loadingDelay: 500 },
	argTypes: {
		debounceMs: { type: 'number', control: { type: 'number', min: 0 } },
		responseMs: { type: 'number', control: { type: 'number', min: 0 } },
		loadingDelay: { type: 'number', control: { type: 'number', min: 0 } },
		keepPrevious: { control: false },
	},
} satisfies Meta<{
	debounceMs?: number;
	responseMs?: number;
	loadingDelay?: number;
	keepPrevious?: boolean;
}>;

export default meta;
export const HidePrevious: StoryObj<typeof meta> = { args: { keepPrevious: false } };
export const KeepPrevious: StoryObj<typeof meta> = { args: { keepPrevious: true } };
