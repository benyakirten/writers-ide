<script lang="ts">
	import { onDestroy, tick, type Snippet } from 'svelte';

	let {
		debounceMs = 350,
		responseMs = 1100,
		pageSize = 5,
		searchable = true,
		multiple = false,
		loadingContent,
	}: {
		debounceMs?: number;
		responseMs?: number;
		pageSize?: number;
		searchable?: boolean;
		multiple?: boolean;
		loadingContent?: Snippet;
	} = $props();

	const projects = [
		{ id: 'first-draft', label: 'First Draft' },
		{ id: 'second-draft', label: 'Second Draft' },
		{ id: 'chapter-notes', label: 'Chapter Notes' },
		{ id: 'research-notes', label: 'Research Notes' },
		{ id: 'outline', label: 'Outline' },
		{ id: 'character-sheet', label: 'Character Sheet' },
		{ id: 'timeline', label: 'Timeline' },
		{ id: 'scene-cards', label: 'Scene Cards' },
		{ id: 'dialogue-pass', label: 'Dialogue Pass' },
		{ id: 'rewrites', label: 'Rewrites' },
		{ id: 'worldbuilding', label: 'Worldbuilding' },
		{ id: 'synopsis', label: 'Synopsis' },
	];
	type Project = (typeof projects)[number];
	const id = $props.id();
	let trigger = $state<HTMLInputElement | HTMLDivElement>();
	let chips = $state<HTMLDivElement>();
	let query = $state('');
	let selected = $state<Project[]>([projects[0]]);
	const selection = $derived(multiple ? selected : selected.slice(0, 1));
	const selectionLabels = $derived(selection.map((option) => option.label).join(', '));
	let available = $state(projects);
	let results = $state<Project[]>([]);
	let viewport = $state<HTMLDivElement>();
	let sentinel = $state<HTMLDivElement>();
	let endObserver: IntersectionObserver | undefined;
	let pageTimer: ReturnType<typeof setTimeout> | undefined;
	let lastRequestedLength = -1;
	let loadingMore = $state(false);
	const pageLength = $derived(Math.max(1, Math.floor(pageSize) || 5));
	const canLoadMore = $derived(results.length < available.length);
	let open = $state(false);
	let phase = $state<'ready' | 'debounce' | 'loading'>('ready');
	let active = $state(-1);
	let timer: ReturnType<typeof setTimeout> | undefined;
	const pending = $derived(phase !== 'ready');
	const showLoading = $derived(open && phase === 'loading');
	const activeResult = $derived(open && !showLoading ? results[active] : undefined);
	const rows = $derived(showLoading ? [] : results);
	const resultCount = $derived(`${rows.length} ${rows.length === 1 ? 'result' : 'results'}`);
	const message = $derived.by(() => {
		if (!open) {
			return '';
		}
		if (pending) {
			return showLoading ? 'Loading results…' : '';
		}
		if (loadingMore) {
			return 'Loading more results…';
		}
		return results.length === 0 ? 'No results.' : `${resultCount}.`;
	});

	function cancel() {
		clearTimeout(timer);
		clearTimeout(pageTimer);
		timer = undefined;
		pageTimer = undefined;
		loadingMore = false;
	}

	function showFirstPage(matches: Project[]) {
		available = matches;
		results = matches.slice(0, pageLength);
		lastRequestedLength = -1;
		if (viewport) {
			viewport.scrollTop = 0;
		}
	}

	async function appendPage(page: Project[]) {
		pageTimer = undefined;
		loadingMore = false;
		if (!page.length) {
			return;
		}
		results = [...results, ...page];
		await tick();
		if (open && !pending && canLoadMore && endObserver && sentinel) {
			// Request a fresh intersection after an append, even if the sentinel stayed visible.
			endObserver.unobserve(sentinel);
			endObserver.observe(sentinel);
		}
	}

	function loadMore() {
		const offset = results.length;
		if (!open || pending || !canLoadMore || loadingMore || lastRequestedLength === offset) {
			return;
		}
		lastRequestedLength = offset;
		loadingMore = true;
		const page = available.slice(offset, offset + pageLength);
		pageTimer = setTimeout(() => void appendPage(page), responseMs);
	}

	$effect(() => {
		if (open && viewport && sentinel) {
			const observer = new IntersectionObserver(
				(entries) => {
					if (entries.some((entry) => entry.isIntersecting)) {
						loadMore();
					}
				},
				{ root: viewport },
			);
			endObserver = observer;
			observer.observe(sentinel);
			return () => {
				observer.disconnect();
				endObserver = undefined;
			};
		}
	});

	onDestroy(cancel);

	function openSearch() {
		if (!open) {
			open = true;
			query = '';
			showFirstPage(projects);
		}
	}

	function toggleSelect() {
		trigger?.focus();
		if (open) {
			close();
		} else {
			openSearch();
		}
	}

	function close() {
		cancel();
		open = false;
		phase = 'ready';
		active = -1;
	}

	function startRequest(text: string) {
		active = -1;
		phase = 'loading';
		const normalized = text.trim().toLocaleLowerCase();
		const matchesQuery = (option: (typeof projects)[number]) =>
			option.label.toLocaleLowerCase().includes(normalized);
		timer = setTimeout(() => {
			const matches = projects.filter(matchesQuery);
			showFirstPage(matches);
			phase = 'ready';
			timer = undefined;
		}, responseMs);
	}

	function search(event: Event & { currentTarget: HTMLInputElement }) {
		const text = event.currentTarget.value;
		openSearch();
		query = text;
		active = -1;
		cancel();
		if (text === '') {
			startRequest(text);
			return;
		}
		phase = 'debounce';
		timer = setTimeout(() => startRequest(text), debounceMs);
	}

	function choose(option: Project | undefined) {
		if (!open || showLoading || !option) {
			return;
		}
		if (multiple) {
			const alreadySelected = selected.some((item) => item.id === option.id);
			selected = alreadySelected
				? selected.filter((item) => item.id !== option.id)
				: [...selected, option];
			return;
		}
		selected = [option];
		close();
	}

	function focusChip(index: number) {
		const button = chips?.querySelectorAll('button')[index];
		(button ?? trigger)?.focus();
	}

	function removeChip(option: Project, index: number) {
		// Move focus before removing the button so its removal cannot dismiss the popup.
		focusChip(index + 1);
		selected = selected.filter((item) => item.id !== option.id);
	}

	function chipKey(event: KeyboardEvent, option: Project, index: number) {
		switch (event.key) {
			case 'ArrowLeft':
				focusChip(Math.max(0, index - 1));
				break;
			case 'ArrowRight':
				focusChip(index + 1);
				break;
			case 'Backspace':
			case 'Delete':
				removeChip(option, index);
				break;
			case 'Escape':
				trigger?.focus();
				close();
				break;
			case 'Tab':
				trigger?.focus();
				return;
			default:
				return;
		}
		event.preventDefault();
	}

	function dismissOutside(event: FocusEvent & { currentTarget: HTMLElement }) {
		const next = event.relatedTarget;
		if (!(next instanceof Node) || !event.currentTarget.contains(next)) {
			close();
		}
	}

	async function revealActive() {
		await tick();
		const option = activeResult;
		if (option) {
			const row = trigger?.ownerDocument.getElementById(`${id}-${option.id}`);
			row?.scrollIntoView({ block: 'nearest' });
			if (active === results.length - 1) {
				loadMore();
			}
		}
	}

	function keydown(event: KeyboardEvent) {
		if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) {
			return;
		}
		const canEnterChips =
			!(trigger instanceof HTMLInputElement) ||
			(trigger.selectionStart === 0 && trigger.selectionEnd === 0);
		if (
			multiple &&
			selection.length &&
			event.key === 'ArrowLeft' &&
			!event.shiftKey &&
			canEnterChips
		) {
			event.preventDefault();
			focusChip(selection.length - 1);
			return;
		}
		if (event.key === 'Escape' && open) {
			event.preventDefault();
			close();
		} else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
			event.preventDefault();
			openSearch();
			if (!showLoading && results.length) {
				active =
					event.key === 'ArrowDown'
						? Math.min(active + 1, results.length - 1)
						: active < 0
							? results.length - 1
							: Math.max(0, active - 1);
				void revealActive();
			}
		} else if (
			(event.key === 'Enter' && (open || !searchable)) ||
			(event.key === ' ' && !searchable)
		) {
			event.preventDefault();
			if (open) {
				choose(activeResult);
			} else {
				openSearch();
			}
		}
	}
</script>

{#snippet loadingIndicator(testId: string)}
	<div class="loading" data-testid={testId} aria-hidden="true">
		{#if loadingContent}
			{@render loadingContent()}
		{:else}
			<span class="spinner"></span>
		{/if}
	</div>
{/snippet}

<section aria-labelledby={`${id}-heading`} onfocusout={dismissOutside}>
	<h2 id={`${id}-heading`}>
		{searchable ? 'Async search prototype' : 'Select scroll pagination prototype'}
	</h2>
	<p>
		Scroll to the end of the project list to load more.
		{#if searchable}Try “nots” and correct it while searching.{/if}
	</p>
	{#if searchable}
		<label for={`${id}-search`}>Project</label>
	{:else}
		<span id={`${id}-label`} class="trigger-label">Project</span>
	{/if}
	{#if multiple && selection.length > 0}
		<div class="chips" bind:this={chips}>
			{#each selection as option, index (option.id)}
				<button
					type="button"
					tabindex="-1"
					aria-label={`Remove ${option.label}`}
					onfocus={() => (active = -1)}
					onclick={() => removeChip(option, index)}
					onkeydown={(event) => chipKey(event, option, index)}
				>
					{option.label} <span aria-hidden="true">×</span>
				</button>
			{/each}
		</div>
	{/if}
	<div class="input-wrap" class:select-only={!searchable}>
		{#if searchable}
			<input
				bind:this={trigger}
				id={`${id}-search`}
				role="combobox"
				aria-autocomplete="list"
				aria-controls={`${id}-list`}
				aria-expanded={open}
				aria-activedescendant={activeResult ? `${id}-${activeResult.id}` : undefined}
				aria-describedby={multiple ? `${id}-selection` : undefined}
				value={open ? query : multiple ? '' : selectionLabels}
				placeholder="Search projects"
				onfocus={openSearch}
				onclick={openSearch}
				oninput={search}
				onkeydown={keydown}
			/>
		{:else}
			<div
				class="select-trigger"
				bind:this={trigger}
				role="combobox"
				tabindex="0"
				aria-labelledby={`${id}-label`}
				aria-haspopup="listbox"
				aria-controls={`${id}-list`}
				aria-expanded={open}
				aria-activedescendant={activeResult ? `${id}-${activeResult.id}` : undefined}
				aria-describedby={multiple ? `${id}-selection` : undefined}
				onclick={toggleSelect}
				onkeydown={keydown}
			>
				{multiple ? 'Choose projects' : selectionLabels || 'Choose a project'}
				<span class="chevron" aria-hidden="true">▾</span>
			</div>
		{/if}
		{#if open && (!pending || rows.length > 0)}
			<span class="result-count" data-testid="result-count" aria-hidden="true">{resultCount}</span>
		{/if}
	</div>
	<p role="status" class="visually-hidden">{message}</p>
	<div class="popup" hidden={!open || (pending && !showLoading && rows.length === 0)}>
		{#if !pending && rows.length === 0}
			<p class="empty" aria-hidden="true">No results.</p>
		{/if}
		{#if showLoading}{@render loadingIndicator('search-loading')}{/if}
		<div
			class="viewport"
			bind:this={viewport}
			id={`${id}-list`}
			role="listbox"
			tabindex="-1"
			data-testid="search-viewport"
			aria-label="Projects"
			aria-multiselectable={multiple || undefined}
			hidden={rows.length === 0}
		>
			{#if open}
				{#each rows as option (option.id)}
					<!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus (the combobox owns keyboard focus) -->
					<div
						id={`${id}-${option.id}`}
						class:active={option === activeResult}
						role="option"
						aria-selected={selection.some((item) => item.id === option.id)}
						onmousedown={(event) => event.preventDefault()}
						onclick={() => choose(option)}
					>
						{option.label}
					</div>
				{/each}
			{/if}
			<div
				class="sentinel"
				bind:this={sentinel}
				hidden={!canLoadMore || pending}
				aria-hidden="true"
				data-testid="search-end"
			></div>
		</div>
		{#if loadingMore}{@render loadingIndicator('load-more')}{/if}
	</div>
	<p id={`${id}-selection`}>
		{multiple ? 'Selected projects' : 'Selected project'}:
		<strong>{selectionLabels || 'None'}</strong>
	</p>
</section>

<style>
	section {
		max-width: 28rem;
		font: 1rem/1.5 system-ui;
	}
	label,
	.trigger-label,
	input {
		display: block;
	}
	input,
	.select-trigger,
	.popup {
		box-sizing: border-box;
		width: 100%;
		border: 1px solid GrayText;
		border-radius: 4px;
		background: Canvas;
		color: CanvasText;
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		margin-block: 0.25rem;
	}
	.chips button {
		border: 1px solid GrayText;
		border-radius: 4px;
		padding: 2px 6px;
		background: Canvas;
		color: CanvasText;
		font: inherit;
		cursor: pointer;
	}
	.input-wrap {
		position: relative;
	}
	input,
	.select-trigger {
		padding: 0.4rem;
		padding-inline-end: 10ch;
		font: inherit;
	}
	.select-trigger {
		padding-inline-end: 12ch;
		cursor: pointer;
	}
	.chevron {
		position: absolute;
		inset-inline-end: 0.5rem;
		inset-block-start: 50%;
		transform: translateY(-50%);
	}
	.select-only .result-count {
		inset-inline-end: 1.8rem;
	}
	.result-count {
		position: absolute;
		inset-inline-end: 0.5rem;
		inset-block-start: 50%;
		transform: translateY(-50%);
		pointer-events: none;
		font-size: 0.85em;
		color: color-mix(in srgb, CanvasText 72%, Canvas);
	}
	.popup {
		margin-top: 0.25rem;
	}
	.empty,
	[role='option'] {
		margin: 0;
		padding: 0.3rem 0.5rem;
	}
	.viewport {
		max-block-size: 10rem;
		overflow-y: auto;
		overflow-anchor: none;
	}
	.sentinel {
		block-size: 1px;
	}
	.loading {
		display: grid;
		place-items: center;
		padding: 10px;
	}
	.spinner {
		width: 20px;
		height: 20px;
		box-sizing: border-box;
		border: 2px solid currentColor;
		border-inline-end-color: transparent;
		border-radius: 50%;
		animation: spin 700ms linear infinite;
	}
	@keyframes spin {
		to {
			transform: rotate(1turn);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.spinner {
			animation: none;
		}
	}
	.visually-hidden {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
		padding: 0;
	}
	[role='option'] {
		cursor: pointer;
	}

	.active {
		background: #1e40af;
		color: white;
	}
</style>
