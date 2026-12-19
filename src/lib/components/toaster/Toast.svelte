<script lang="ts">
	import { Toast as ToastCard } from '@writers-ide/components';
	import { Icon } from '@steeze-ui/svelte-icon';
	import { Pause, Play, X } from '@steeze-ui/phosphor-icons';

	import IconButton from '$lib/components/IconButton.svelte';
	import type { Toast } from '$lib/services/toaster.svelte';
	import ToastManager from '$lib/services/toaster.svelte';

	let {
		toast,
	}: {
		toast: Toast;
	} = $props();

	const percentage = $derived.by(() =>
		toast.timeLeft && toast.duration ? (toast.timeLeft / toast.duration) * 100 : 0,
	);
</script>

<ToastCard message={toast.message} remaining={percentage}>
	{#snippet controls()}
		{#if percentage}
			{#if toast.interval !== null}
				<IconButton label="Pause Toast" tooltipDirection="vertical" onclick={() => toast.stop()}>
					{#snippet icon()}
						<Icon src={Pause} size="16px" />
					{/snippet}
				</IconButton>
			{:else}
				<IconButton label="Resume Toast" tooltipDirection="vertical" onclick={() => toast.start()}>
					{#snippet icon()}
						<Icon src={Play} size="16px" />
					{/snippet}
				</IconButton>
			{/if}
		{/if}
		<IconButton
			label="Dismiss Toast"
			tooltipDirection="vertical"
			onclick={() => ToastManager.removeToast(toast.id)}
		>
			{#snippet icon()}
				<Icon src={X} size="16px" />
			{/snippet}
		</IconButton>
	{/snippet}
</ToastCard>
