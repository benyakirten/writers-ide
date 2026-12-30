<script lang="ts">
	import { DropdownMenu, type DropdownMenuGroup } from '@writers-ide/components';

	let { getGroups }: { getGroups: () => DropdownMenuGroup[] } = $props();
</script>

<DropdownMenu label="File" groups={getGroups()} />
