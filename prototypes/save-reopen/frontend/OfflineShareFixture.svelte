<script module lang="ts">
	export function downloadShareCopy(text: string, filename: string): void {
		const blob = new Blob([text], { type: 'application/json' });
		const url = URL.createObjectURL(blob);
		const link = document.createElement('a');
		link.href = url;
		link.download = filename;
		document.body.append(link);
		link.click();
		link.remove();
		// Give the browser time to start reading the download.
		setTimeout(() => URL.revokeObjectURL(url), 1000);
	}
</script>

<script lang="ts">
	import { appendShareParagraph, openShareCopy, readShareFile } from './project-share-copy';

	type Copy = { text: string; content: ReturnType<typeof openShareCopy> };

	let copy = $state.raw<Copy>();
	let paragraph = $state('');
	let loading = $state(false);
	let message = $state('');

	function decode(text: string): Copy {
		const content = openShareCopy(text);
		return { text, content };
	}

	async function open(event: Event): Promise<void> {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file) {
			return;
		}
		input.value = '';
		copy = undefined;
		paragraph = '';
		message = '';
		loading = true;
		try {
			const text = await readShareFile(file);
			copy = decode(text);
			message = 'Share copy opened.';
		} catch (cause) {
			message = `Could not open share copy: ${cause}`;
		} finally {
			loading = false;
		}
	}

	function append(): void {
		if (!copy) {
			return;
		}
		try {
			const text = appendShareParagraph(copy.text, paragraph);
			copy = decode(text);
			paragraph = '';
			message = 'Paragraph added to the copy. Download the copy to keep or return it.';
		} catch (cause) {
			message = `Could not add paragraph: ${cause}`;
		}
	}
</script>

<section id="detached-share-editor" aria-labelledby="detached-share-heading">
	<h2 id="detached-share-heading">Detached share editor</h2>
	<p>Open a Chapter Five share file to edit it here. This does not change the project.</p>
	<label
		>Open detached share file <input
			type="file"
			accept=".json,application/json"
			disabled={loading}
			onchange={open}
		/></label
	>
	<p role="status">{message}</p>
	{#if copy}
		{@const { text, content } = copy}
		<div aria-label="Detached Chapter Five" role="region">
			<pre>{content.doc.textBetween(0, content.doc.content.size, '\n\n')}</pre>
			<p>Linked note: {content.notes[0]?.text ?? 'None'}</p>
		</div>
		<label>Paragraph to append <textarea bind:value={paragraph}></textarea></label>
		<button onclick={append} disabled={!paragraph.trim()}>Append paragraph to copy</button>
		<button onclick={() => downloadShareCopy(text, 'chapter-five-returned-copy.json')}
			>Download detached copy</button
		>
	{/if}
</section>
