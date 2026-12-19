import type { Snippet } from 'svelte';
export type SelectOption = { id: string; label: string; disabled?: boolean };

export type PickerOptionContent = {
	option: SelectOption;
	selected: boolean;
	active: boolean;
	highlighted: boolean;
};
export type PickerChipContent = { option: SelectOption; readonly: boolean };

type PickerBaseProps = {
	label: string;
	options: readonly SelectOption[];
	highlightedId?: string;
	readonly?: boolean;
	placeholder: string;
	emptyLabel: string;
	optionContent?: Snippet<[PickerOptionContent]>;
	emptyContent?: Snippet<[{ label: string; query: string }]>;
};

export type PickerProps = PickerBaseProps &
	(
		| {
				multiple?: false;
				value: string | null;
				onValueChange: (value: string) => void;
				selectedContent?: Snippet<[{ option: SelectOption }]>;
		  }
		| {
				multiple: true;
				value: readonly string[];
				onValueChange: (value: string[]) => void;
				removeLabel: (option: SelectOption) => string;
				chipContent?: Snippet<[PickerChipContent]>;
		  }
	);
