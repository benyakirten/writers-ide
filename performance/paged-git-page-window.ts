import type { Page } from '@playwright/test';

export async function startRenderedPageWindow(page: Page) {
	return page.evaluateHandle(async (path) => {
		const {
			PageObserver,
		}: typeof import('../src/lib/editor/state/pagination/page-observer.svelte') = await import(
			path
		);
		if (!CSS.supports('content-visibility', 'hidden')) {
			throw new Error('This browser does not support skipping page contents.');
		}
		const sheet = new CSSStyleSheet();
		document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
		let frame = 0;
		let state = { mounted: 0, hidden: 0 };
		let rule = '';

		function sync(): void {
			const observed = Object.values(PageObserver.map).find(({ view }) =>
				view.dom.matches('[aria-label="Paged chapter"]'),
			);
			let nextRule = '';
			if (observed) {
				const { view, viewedPage, paginatedTo } = observed;
				const mounted = view.state.doc.childCount;
				// Use whole bands to avoid rewriting the stylesheet at each page advance.
				const hideBefore =
					Math.floor(Math.max(0, Math.min(viewedPage - 4, paginatedTo - 2)) / 8) * 8;
				const selection = view.state.selection;
				const preserveFrom = Math.max(0, selection.$from.index(0) - 1);
				const preserveThrough = Math.min(mounted - 1, selection.$to.index(0) + 1);
				const preserved = Math.max(0, Math.min(hideBefore, preserveThrough + 1) - preserveFrom);
				state = { mounted, hidden: hideBefore - preserved };
				if (state.hidden > 0) {
					const prefix = `[aria-label="Paged chapter"] > .prosemirror-page:nth-child(-n + ${hideBefore})`;
					const selectionBand = `:nth-child(n + ${preserveFrom + 1}):nth-child(-n + ${preserveThrough + 1})`;
					nextRule = `${prefix}:not(${selectionBand}) { content-visibility: hidden; }`;
				}
			} else {
				state = { mounted: 0, hidden: 0 };
			}
			if (rule !== nextRule) {
				sheet.replaceSync(nextRule);
				rule = nextRule;
			}
			frame = requestAnimationFrame(sync);
		}

		frame = requestAnimationFrame(sync);
		return {
			snapshot: () => state,
			stop() {
				cancelAnimationFrame(frame);
				document.adoptedStyleSheets = document.adoptedStyleSheets.filter((item) => item !== sheet);
			},
		};
	}, '/src/lib/editor/state/page-observer.svelte.ts');
}
