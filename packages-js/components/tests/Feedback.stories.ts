import type { Meta, StoryObj } from '@storybook/svelte';
import FeedbackFixture from './FeedbackFixture.svelte';

const meta = {
	title: 'Components/Feedback',
	id: 'components-feedback',
	component: FeedbackFixture,
} satisfies Meta<typeof FeedbackFixture>;

export default meta;
export const DialogAndToasts: StoryObj<typeof meta> = {};
