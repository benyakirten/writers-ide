<script lang="ts">
	import Picker from './Picker.svelte';
	import type { PickerProps } from './picker-types';

	let props: PickerProps = $props();
</script>

<Picker {...props} searchable />
