<script lang="ts">
	import Picker, { type PickerProps } from './Picker.svelte';

	let props: PickerProps = $props();
</script>

<Picker {...props} searchable />
