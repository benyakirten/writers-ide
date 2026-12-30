<script lang="ts">
	import { onDestroy } from 'svelte';
	import IncrementalManuscriptEditor from '../../../src/lib/editor/local-project/IncrementalManuscriptEditor.svelte';
	import { decodeChapter } from '../../../src/lib/editor/local-project/document';
	import type { Chapter } from '../../../src/lib/editor/local-project/project';

	const { paginated = false }: { paginated?: boolean } = $props();
	const catalog = Array.from({ length: 18 }, (_, i) => ({
		id: String(i + 1),
		title: `Chapter ${i + 1}`,
	}));
	let holdNext = $state(false);
	let held = $state(false);
	let releaseRead: ((success: boolean) => void) | undefined;
	let reads = $state<number[]>([]);

	async function loadBody({ id }: Chapter) {
		reads = [...reads, Number(id)];
		if (holdNext) {
			holdNext = false;
			held = true;
			const success = await new Promise<boolean>((resolve) => (releaseRead = resolve));
			held = false;
			releaseRead = undefined;
			if (!success) {
				throw new Error('Chapter read failed.');
			}
		}
		const text = `Text of chapter ${id}. `;
		const content = [
			{
				type: 'paragraph',
				content: [{ type: 'text', text: text.repeat(paginated ? 22 : 12).trimEnd() }],
			},
		];
		return decodeChapter(JSON.stringify({ type: 'doc', content }));
	}

	onDestroy(() => releaseRead?.(false));
</script>

<h1>Incremental manuscript trial</h1>
<label><input type="checkbox" bind:checked={holdNext} /> Hold next read</label>
{#if held}
	<button type="button" onclick={() => releaseRead?.(true)}>Release read</button>
	<button type="button" onclick={() => releaseRead?.(false)}>Fail read</button>
{/if}
<IncrementalManuscriptEditor {catalog} initialId="2" {loadBody} {paginated} diagnostics />
<output data-testid="reads">{JSON.stringify(reads)}</output>
