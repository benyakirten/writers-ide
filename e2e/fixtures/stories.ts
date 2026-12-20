import type { ArgumentsArgs } from '../../src/stories/performance/Arguments.svelte';
import type { PaginationSearchArgs } from '../../src/stories/performance/PaginationSearch.svelte';

/** Explicit IDs keep display-title changes from breaking automation. */
export type StoryArgs = {
	'Components/Select/Scroll pagination': {
		pageSize?: number;
		responseMs?: number;
		multiple?: boolean;
	};
	'Components/Combobox/Async search': {
		debounceMs?: number;
		responseMs?: number;
		pageSize?: number;
		multiple?: boolean;
	};
	'Components/Feedback/Dialog and toasts': Record<string, never>;
	'Components/Combobox/Multiple': { count?: number; initialSelection?: number; readonly?: boolean };
	'Components/Select/Multiple': { count?: number; initialSelection?: number; readonly?: boolean };
	'Components/Combobox/Projects': { count?: number; initialSelection?: number; readonly?: boolean };
	'Components/Select/Projects': {
		count?: number;
		initialSelection?: number;
		readonly?: boolean;
		custom?: boolean;
		disableSecond?: boolean;
	};
	'Components/Dropdown menu/Bar settings': { atBottom?: boolean };
	'Components/Tooltip composition/Shared provider': {
		disabled?: boolean;
		showFirst?: boolean;
		showSecond?: boolean;
	};
	'Performance/Pagination search/Paragraph': PaginationSearchArgs;
	'Performance/Harness arguments/Echo': ArgumentsArgs;
};

export type StoryName = keyof StoryArgs;

export const stories = {
	'Components/Select/Scroll pagination': {
		id: 'components-select--scroll-pagination',
		args: ['pageSize', 'responseMs', 'multiple'],
	},
	'Components/Combobox/Async search': {
		id: 'components-combobox--async-search',
		args: ['debounceMs', 'responseMs', 'pageSize', 'multiple'],
	},
	'Components/Feedback/Dialog and toasts': {
		id: 'components-feedback--dialog-and-toasts',
		args: [],
	},
	'Components/Combobox/Multiple': {
		id: 'components-combobox--multiple',
		args: ['count', 'initialSelection', 'readonly'],
	},
	'Components/Select/Multiple': {
		id: 'components-select--multiple',
		args: ['count', 'initialSelection', 'readonly'],
	},
	'Components/Combobox/Projects': {
		id: 'components-combobox--projects',
		args: ['count', 'initialSelection', 'readonly'],
	},
	'Components/Select/Projects': {
		id: 'components-select--projects',
		args: ['count', 'initialSelection', 'readonly', 'custom', 'disableSecond'],
	},
	'Components/Dropdown menu/Bar settings': {
		id: 'components-dropdown-menu--bar-settings',
		args: ['atBottom'],
	},
	'Components/Tooltip composition/Shared provider': {
		id: 'components-tooltip-composition--shared-provider',
		args: ['disabled', 'showFirst', 'showSecond'],
	},
	'Performance/Harness arguments/Echo': {
		id: 'performance-harness-arguments--echo',
		args: ['label', 'enabled', 'amount', 'optional'],
	},
	'Performance/Pagination search/Paragraph': {
		id: 'performance-pagination-search--paragraph',
		args: ['repetitions', 'spanSize', 'linesToKeep', 'content', 'width'],
	},
} as const satisfies Record<StoryName, { id: string; args: readonly string[] }>;
