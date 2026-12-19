const inset = 8;
const gap = 4;

/** Position an open popup even when its anchor moves without a resize or scroll event. */
export function anchorPopup(
	popup: HTMLElement,
	anchor: HTMLElement,
	maxHeight = Infinity,
	keepMounted = false,
): () => void {
	const document = popup.ownerDocument;
	const view = document.defaultView;
	if (!view) {
		return () => {};
	}

	const topLayer = typeof popup.showPopover === 'function';
	const parent = popup.parentNode;
	const nextSibling = popup.nextSibling;
	if (topLayer) {
		popup.setAttribute('popover', 'manual');
		popup.showPopover();
	} else {
		document.body.append(popup);
	}

	let frame = 0;
	let signature = '';

	function reposition() {
		const bounds = anchor.getBoundingClientRect();
		const width = document.documentElement.clientWidth;
		const height = document.documentElement.clientHeight;
		const popupWidth = popup.offsetWidth;
		const contentHeight = popup.scrollHeight + popup.offsetHeight - popup.clientHeight;
		const popupHeight = Math.min(contentHeight, maxHeight);
		const geometry = `${bounds.left},${bounds.top},${bounds.bottom},${width},${height},${popupWidth},${popupHeight}`;
		if (geometry !== signature) {
			signature = geometry;
			const below = Math.max(0, height - inset - bounds.bottom - gap);
			const above = Math.max(0, bounds.top - inset - gap);
			const flip = popupHeight > below && above > below;
			const available = Math.min(maxHeight, flip ? above : below);
			const renderedHeight = Math.min(available, popupHeight);
			const top = flip ? bounds.top - gap - renderedHeight : bounds.bottom + gap;
			const left = Math.min(bounds.left, width - inset - popupWidth);
			popup.style.maxWidth = `${Math.max(0, width - 2 * inset)}px`;
			popup.style.maxHeight = `${available}px`;
			popup.style.left = `${Math.max(inset, left)}px`;
			popup.style.top = `${Math.max(inset, top)}px`;
		}
		frame = view?.requestAnimationFrame(reposition) ?? 0;
	}

	reposition();
	return () => {
		view.cancelAnimationFrame(frame);
		if (topLayer) {
			popup.hidePopover();
		} else if (keepMounted && parent?.isConnected && popup.isConnected) {
			parent.insertBefore(popup, nextSibling?.parentNode === parent ? nextSibling : null);
		} else {
			popup.remove();
		}
	};
}
