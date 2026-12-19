<script lang="ts">
	import { Toaster as ToastList } from '@writers-ide/components';
	import { MAX_Z_INDEX } from '$lib/constants';
	import ToastManager from '$lib/services/toaster.svelte';
	import Toast from './Toast.svelte';
</script>

<ToastList zIndex={MAX_Z_INDEX - 1}>
	{#each ToastManager.toasts as toast (toast.id)}
		<Toast {toast} />
	{/each}
</ToastList>
