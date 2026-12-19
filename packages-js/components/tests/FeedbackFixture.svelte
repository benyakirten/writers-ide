<script lang="ts">
	import { Modal, Toast, Toaster } from '../index';

	let open = $state(false);
	let visible = $state(false);
</script>

<button type="button" onclick={() => (open = true)}>Open details</button>
<button type="button" onclick={() => (visible = true)}>Show notification</button>
<Modal {open} label="Details" closeLabel="Close details" onclose={() => (open = false)}>
	<p>More information.</p>
</Modal>
<Toaster>
	{#if visible}
		<Toast remaining={60}>
			{#snippet message()}<strong>Project updated.</strong>{/snippet}
			{#snippet controls()}
				<button type="button" onclick={() => (visible = false)}>Dismiss notification</button>
			{/snippet}
		</Toast>
	{/if}
</Toaster>
