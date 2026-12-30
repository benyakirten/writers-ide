export type Entry = {
	id: string;
	label: string;
	shortcut?: string;
	disabled?: boolean;
	onselect: () => void;
	checked?: boolean;
};

export type DropdownMenuGroup = { label?: string; items: readonly Entry[] };
