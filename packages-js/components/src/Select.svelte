<script module lang="ts">
	export type { SelectOption } from './Picker.svelte';
</script>

<script lang="ts">
	import Picker, { type PickerProps } from './Picker.svelte';

	let props: PickerProps = $props();
</script>

<Picker {...props} />
