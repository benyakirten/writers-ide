import type { Node } from 'prosemirror-model';
import { Plugin, PluginKey } from 'prosemirror-state';
import { Decoration, DecorationSet, type EditorView } from 'prosemirror-view';
import { PROSEMIRROR_PAGE_CLASS } from '../prosemirror/view/constants';
import {
	PageLayoutManager,
	type PageLayoutProvenance,
} from '../state/pagination/page-layout.svelte';

type Range = { from: number; to: number };
const buffer = 3;
const placeholderSelector = '[data-page-placeholder]';

export function selectionContainsPagePlaceholder(view: EditorView): boolean {
	const { $from, $to } = view.state.selection;
	for (let page = $from.index(0); page <= $to.index(0); page++) {
		if (view.dom.children.item(page)?.matches(placeholderSelector)) {
			return true;
		}
	}
	return false;
}

function pageWindow(view: EditorView, viewport: HTMLElement): Range {
	const first = view.dom.firstElementChild?.getBoundingClientRect();
	const second = view.dom.children[1]?.getBoundingClientRect();
	const pitch = first && second ? second.top - first.top : 0;
	if (!first || pitch <= 0) {
		return { from: 0, to: view.state.doc.childCount };
	}
	const bounds = viewport.getBoundingClientRect();
	return {
		from: Math.max(0, Math.floor((bounds.top - first.top) / pitch) - buffer),
		to: Math.ceil((bounds.bottom - first.top) / pitch) + buffer,
	};
}

export function createPagedChapterWindow(viewport: HTMLElement, provenance: PageLayoutProvenance) {
	const key = new PluginKey('project-page-window');
	let visible: Range = { from: 0, to: 5 };
	let measured = -1;
	let frame = 0;
	let mountedCount = 0;

	function prepare(view: EditorView, page: number): void {
		measured = page;
		const pages = view.dom.children;
		if (
			pages.item(page)?.matches(placeholderSelector) ||
			pages.item(page + 1)?.matches(placeholderSelector)
		) {
			view.dispatch(view.state.tr.setMeta(key, true).setMeta('addToHistory', false));
		}
	}

	function preserveViewport<T>(run: () => T): T {
		const top = viewport.scrollTop;
		try {
			return run();
		} finally {
			// Remounting page contents can make WebKit scroll to its DOM selection.
			if (viewport.scrollTop !== top) {
				viewport.scrollTop = top;
			}
		}
	}

	class WindowedLayout extends PageLayoutManager {
		override reunitePeerParagraphsInRange(view: EditorView, from: number, to?: number): void {
			preserveViewport(() => {
				prepare(view, from);
				super.reunitePeerParagraphsInRange(view, from, to);
			});
		}

		override paginate(view: EditorView, page: number): number | null {
			return preserveViewport(() => {
				prepare(view, page);
				return super.paginate(view, page);
			});
		}
	}

	const plugin = new Plugin({
		key,
		props: {
			decorations(state) {
				if (state.doc.childCount <= 12) {
					return DecorationSet.empty;
				}
				const decorations: Decoration[] = [];
				const anchor = state.selection.$anchor.index(0);
				const head = state.selection.$head.index(0);
				state.doc.forEach((page, position, index) => {
					if (
						(index >= visible.from && index < visible.to) ||
						Math.abs(index - anchor) <= 1 ||
						Math.abs(index - head) <= 1 ||
						(measured >= 0 && Math.abs(index - measured) <= 1)
					) {
						return;
					}
					decorations.push(
						Decoration.node(position, position + page.nodeSize, {}, { placeholder: true }),
					);
				});
				return DecorationSet.create(state.doc, decorations);
			},
			nodeViews: {
				page(node, _view, _getPos, decorations) {
					const isPlaceholder = decorations.some((decoration) => decoration.spec.placeholder);
					const dom = viewport.ownerDocument.createElement('div');
					dom.className = PROSEMIRROR_PAGE_CLASS;
					function updateAttributes(page: Node): void {
						dom.dataset.index = String(page.attrs.index);
						if (typeof page.attrs.chapterStart === 'string') {
							dom.dataset.chapterStart = page.attrs.chapterStart;
						} else {
							delete dom.dataset.chapterStart;
						}
					}
					updateAttributes(node);
					if (isPlaceholder) {
						dom.dataset.pagePlaceholder = '';
						dom.setAttribute('aria-hidden', 'true');
						dom.contentEditable = 'false';
					}
					return {
						dom,
						contentDOM: isPlaceholder ? undefined : dom,
						update(next, decorations) {
							const skip = decorations.some((decoration) => decoration.spec.placeholder);
							if (next.type !== node.type || skip !== isPlaceholder) {
								return false;
							}
							updateAttributes(next);
							return true;
						},
					};
				},
			},
		},
		view(view) {
			function refresh(): void {
				frame = 0;
				if (view.composing) {
					return;
				}
				const next = pageWindow(view, viewport);
				if (next.from !== visible.from || next.to !== visible.to) {
					visible = next;
					preserveViewport(() => {
						view.dispatch(view.state.tr.setMeta(key, true).setMeta('addToHistory', false));
					});
				}
			}
			function schedule(): void {
				if (!frame) {
					frame = requestAnimationFrame(refresh);
				}
			}
			const resize = new ResizeObserver(schedule);
			resize.observe(viewport);
			viewport.addEventListener('scroll', schedule, { passive: true });
			view.dom.addEventListener('compositionend', schedule);
			return {
				update(view) {
					const count = view.state.doc.childCount;
					if (count !== mountedCount) {
						mountedCount = count;
						schedule();
					}
				},
				destroy() {
					resize.disconnect();
					cancelAnimationFrame(frame);
					viewport.removeEventListener('scroll', schedule);
					view.dom.removeEventListener('compositionend', schedule);
				},
			};
		},
	});
	return { plugin, layout: new WindowedLayout(provenance) };
}
