export const scrollLayoutBatchSize = 40;
const revealDistancePx = 96;
const scrollerClass = 'bulk-undo-scroll-layout';
const pageSelector = ':scope > .ProseMirror > .prosemirror-page';

function hiddenTailRule(revealed: number): string {
	return `.${scrollerClass} > .ProseMirror > .prosemirror-page > :nth-child(n + ${revealed + 1}) { display: none; }`;
}

export function enableScrollLayout(host: HTMLElement) {
	const document = host.ownerDocument;
	const sheet = new CSSStyleSheet();
	let revealed = scrollLayoutBatchSize;
	let previousTop = 0;
	sheet.replaceSync(hiddenTailRule(revealed));
	document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
	host.classList.add(scrollerClass);
	host.tabIndex = 0;
	host.setAttribute('role', 'region');
	host.setAttribute('aria-label', 'Scrollable chapter text');
	host.dataset.revealedBlocks = String(revealed);
	host.addEventListener('scroll', onScroll, { passive: true });

	function onScroll(): void {
		const top = host.scrollTop;
		const movedDown = top > previousTop;
		previousTop = top;
		if (!movedDown || host.scrollHeight - host.clientHeight - top > revealDistancePx) {
			return;
		}
		const page = host.querySelector(pageSelector);
		const total = page?.childElementCount ?? 0;
		if (total <= revealed) {
			return;
		}
		revealed = Math.min(total, revealed + scrollLayoutBatchSize);
		// Keep the layout rule outside ProseMirror's observed content DOM.
		sheet.replaceSync(hiddenTailRule(revealed));
		host.dataset.revealedBlocks = String(revealed);
	}

	return function disposeScrollLayout(): void {
		host.removeEventListener('scroll', onScroll);
		const retainedSheets = document.adoptedStyleSheets.filter((candidate) => candidate !== sheet);
		document.adoptedStyleSheets = retainedSheets;
	};
}
